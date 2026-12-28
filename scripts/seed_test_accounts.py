#!/usr/bin/env python3
"""Seed rich test trainer + client accounts into gym-note.db.

Creates:
  trainer@test.local  (trainer, admin, coaching workspace "Test Trainer's Coaching")
  client@test.local   (client, linked to trainer, calendar shared)

Passwords are Argon2id hashes matching the defaults embedded below (supplied
out-of-band when accounts are created). The script is idempotent: re-running upserts accounts/settings and skips existing seeded
records so it can be run against a fresh or partially seeded database.

Usage:
  python3 scripts/seed_test_accounts.py [--db PATH]
"""
import argparse
import hashlib
import importlib.util
import json
import os
import random
import sqlite3
import struct
import sys
import zlib
from datetime import date, datetime, time, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo

ROOT = Path(__file__).resolve().parent.parent

TRAINER_EMAIL = "trainer@test.local"
CLIENT_EMAIL = "client@test.local"
TRAINER_PASSWORD_HASH = "$argon2id$v=19$m=19456,t=2,p=1$Yo9VsKoZ1RqfOnDzQkV5KA$vNGxrxHMjMdOLunReavFjNUMFsfGxaExPYYHfFis/I8"
CLIENT_PASSWORD_HASH = "$argon2id$v=19$m=19456,t=2,p=1$bwQ24xweepXYvwTW4M32IA$JWjpfU3Mfv78G+4b9VY1mTzzm4nBNOfJ+JUcaIYnpj8"

TRAINER_TZ = "America/Denver"
TZ = ZoneInfo(TRAINER_TZ)


def load_demo():
    spec = importlib.util.spec_from_file_location(
        "seed_program_demo", Path(__file__).resolve().parent / "seed_program_demo.py"
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def local_to_utc_naive(d: date, hhmm: str) -> str:
    hour, minute = map(int, hhmm.split(":"))
    dt = datetime.combine(d, time(hour, minute)).replace(tzinfo=TZ)
    return dt.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S")


def monday_of(d: date) -> date:
    return d - timedelta(days=d.weekday())


def ensure_user(conn, name, email, phone, role, password_hash, is_admin, timezone_name, currency, theme):
    row = conn.execute("SELECT id FROM users WHERE email = ? COLLATE NOCASE", (email,)).fetchone()
    if row:
        uid = row[0]
        conn.execute(
            """UPDATE users SET name=?, phone=?, role=?, password_hash=?, is_admin=?,
                   default_weight_unit='lb', default_rest_sec=90, warn_minutes=75,
                   cancel_cutoff_hours=24, advance_booking_days=365,
                   timezone=?, currency=?, theme=? WHERE id=?""",
            (name, phone, role, password_hash, is_admin, timezone_name, currency, theme, uid),
        )
        return uid
    cur = conn.execute(
        """INSERT INTO users
           (name, email, phone, role, password_hash, is_admin, default_weight_unit,
            default_rest_sec, warn_minutes, cancel_cutoff_hours, advance_booking_days,
            timezone, currency, theme)
           VALUES (?, ?, ?, ?, ?, ?, 'lb', 90, 75, 24, 365, ?, ?, ?)""",
        (name, email, phone, role, password_hash, is_admin, timezone_name, currency, theme),
    )
    return cur.lastrowid


def ensure_workspace(conn, owner_id, name, kind, review_scope=None):
    row = conn.execute(
        "SELECT id FROM workspaces WHERE owner_id=? AND kind=? AND name=?",
        (owner_id, kind, name),
    ).fetchone()
    if row:
        wid = row[0]
        if review_scope:
            conn.execute("UPDATE workspaces SET review_scope=? WHERE id=?", (review_scope, wid))
        return wid
    cur = conn.execute(
        "INSERT INTO workspaces (name, kind, owner_id, review_scope) VALUES (?, ?, ?, ?)",
        (name, kind, owner_id, review_scope or "all"),
    )
    return cur.lastrowid


def ensure_member(conn, workspace_id, user_id, role, status="active", calendar_shared=0, invited_by=None):
    row = conn.execute(
        "SELECT id FROM workspace_members WHERE workspace_id=? AND user_id=?",
        (workspace_id, user_id),
    ).fetchone()
    if row:
        conn.execute(
            "UPDATE workspace_members SET role=?, status=?, calendar_shared=COALESCE(?, calendar_shared), invited_by=COALESCE(?, invited_by) WHERE id=?",
            (role, status, calendar_shared, invited_by, row[0]),
        )
        return row[0]
    cur = conn.execute(
        """INSERT INTO workspace_members (workspace_id, user_id, role, status, calendar_shared, invited_by)
           VALUES (?, ?, ?, ?, ?, ?)""",
        (workspace_id, user_id, role, status, calendar_shared, invited_by),
    )
    return cur.lastrowid


def seed_accounts(conn):
    trainer_id = ensure_user(
        conn, "Test Trainer", TRAINER_EMAIL, "+1 555-0100", "trainer",
        TRAINER_PASSWORD_HASH, 1, TRAINER_TZ, "CAD", "slate",
    )
    client_id = ensure_user(
        conn, "Test Client", CLIENT_EMAIL, "+1 555-0101", "client",
        CLIENT_PASSWORD_HASH, 0, TRAINER_TZ, "USD", "nord",
    )

    trainer_personal = ensure_workspace(conn, trainer_id, "Test Trainer's Log", "personal")
    ensure_member(conn, trainer_personal, trainer_id, "owner", "active")

    coaching = ensure_workspace(conn, trainer_id, "Test Trainer's Coaching", "coaching", "all")
    ensure_member(conn, coaching, trainer_id, "owner", "active")
    ensure_member(conn, coaching, client_id, "client", "active", 1, trainer_id)

    client_personal = ensure_workspace(conn, client_id, "Test Client's Log", "personal")
    ensure_member(conn, client_personal, client_id, "owner", "active")

    if not conn.execute(
        "SELECT 1 FROM trainer_clients WHERE trainer_id=? AND client_id=?",
        (trainer_id, client_id),
    ).fetchone():
        conn.execute(
            "INSERT INTO trainer_clients (trainer_id, client_id, status, calendar_shared) VALUES (?, ?, 'active', 1)",
            (trainer_id, client_id),
        )
    else:
        conn.execute(
            "UPDATE trainer_clients SET status='active', calendar_shared=1 WHERE trainer_id=? AND client_id=?",
            (trainer_id, client_id),
        )

    conn.execute(
        """INSERT INTO client_profiles
           (user_id, date_of_birth, address, emergency_contact_name, emergency_contact_phone, goals, tags, updated_at)
           VALUES (?, '1992-04-18', '123 Main St, Vancouver, BC', 'Jordan Rivera', '+1 555-0199',
                   'Build strength and confidence in the gym; lose 10 lb of body fat while adding lean mass; bench 225 lb.',
                   'strength, fat-loss, beginner, 3x/week', datetime('now'))
           ON CONFLICT(user_id) DO UPDATE SET
             date_of_birth=excluded.date_of_birth, address=excluded.address,
             emergency_contact_name=excluded.emergency_contact_name,
             emergency_contact_phone=excluded.emergency_contact_phone,
             goals=excluded.goals, tags=excluded.tags, updated_at=datetime('now')""",
        (client_id,),
    )

    conn.execute(
        """INSERT INTO trainer_tax_settings
           (trainer_id, tax_label, tax_rate_percent, tax_inclusive, tax_number, business_name,
            business_email, business_phone, business_address, updated_at)
           VALUES (?, 'GST', 5.0, 0, 'GST123456789RT0001', 'Test Trainer Strength Co.',
                   'billing@testtrainer.local', '+1 555-0100', '500 Granville St, Vancouver, BC', datetime('now'))
           ON CONFLICT(trainer_id) DO UPDATE SET
             tax_label=excluded.tax_label, tax_rate_percent=excluded.tax_rate_percent,
             tax_inclusive=excluded.tax_inclusive, tax_number=excluded.tax_number,
             business_name=excluded.business_name, business_email=excluded.business_email,
             business_phone=excluded.business_phone, business_address=excluded.business_address,
             updated_at=datetime('now')""",
        (trainer_id,),
    )
    conn.execute(
        """INSERT OR IGNORE INTO trainer_payment_settings
           (trainer_id, stripe_secret_key, stripe_publishable_key, stripe_webhook_secret)
           VALUES (?, '', '', '')""",
        (trainer_id,),
    )

    return trainer_id, client_id, coaching, client_personal


def ensure_plan(conn, trainer_id, name, sessions_per_week, price_cents, session_type="one_on_one", group_size=1):
    row = conn.execute(
        "SELECT id FROM trainer_plans WHERE trainer_id=? AND name=?",
        (trainer_id, name),
    ).fetchone()
    if row:
        pid = row[0]
        conn.execute(
            """UPDATE trainer_plans SET sessions_per_week=?, price_cents=?, billing_interval='monthly',
                   active=1, session_type=?, group_size=?, currency='cad' WHERE id=?""",
            (sessions_per_week, price_cents, session_type, group_size, pid),
        )
        return pid
    cur = conn.execute(
        """INSERT INTO trainer_plans
           (trainer_id, name, sessions_per_week, price_cents, billing_interval, active, session_type, group_size, currency)
           VALUES (?, ?, ?, ?, 'monthly', 1, ?, ?, 'cad')""",
        (trainer_id, name, sessions_per_week, price_cents, session_type, group_size),
    )
    return cur.lastrowid


def seed_billing(conn, trainer_id, client_id, today):
    plan_id = ensure_plan(conn, trainer_id, "1:1 Online Coaching", 2, 24000)
    ensure_plan(conn, trainer_id, "Hybrid Strength Coaching", 3, 32000)
    ensure_plan(conn, trainer_id, "Small Group Strength", 2, 15000, session_type="group", group_size=4)
    ensure_plan(conn, trainer_id, "1:1 Starter", 1, 15000)

    row = conn.execute(
        """SELECT id FROM subscriptions
           WHERE trainer_id=? AND client_id=? AND plan_id=? AND status='active' ORDER BY id LIMIT 1""",
        (trainer_id, client_id, plan_id),
    ).fetchone()
    if row:
        sub_id = row[0]
    else:
        month_start = today.replace(day=1)
        next_month = (month_start + timedelta(days=32)).replace(day=1)
        cur = conn.execute(
            """INSERT INTO subscriptions
               (plan_id, trainer_id, client_id, sessions_per_week, base_price_cents,
                discount_percent, discount_cents, final_price_cents, billing_interval, status,
                started_at, current_period_end, billing_method, currency,
                billing_period_start, billing_period_end, next_invoice_date)
               VALUES (?, ?, ?, 2, 24000, 10.0, 2400, 21600, 'monthly', 'active',
                       ?, ?, 'offline', 'cad', ?, ?, ?)""",
            (
                plan_id, trainer_id, client_id,
                (today - timedelta(days=82)).isoformat(),
                next_month.isoformat(),
                month_start.isoformat(),
                next_month.isoformat(),
                next_month.isoformat(),
            ),
        )
        sub_id = cur.lastrowid

    seller = (
        "Test Trainer Strength Co.", "billing@testtrainer.local", "+1 555-0100",
        "500 Granville St, Vancouver, BC", "GST", "GST123456789RT0001",
    )

    def ensure_invoice(ref, *, subscription_id, amount_cents, paid_cents, status, kind,
                       invoice_number, due_date, created_at, paid_at, description, notes,
                       subtotal_cents, tax_label, tax_rate, tax_cents, lines, period_start=None, period_end=None):
        row = conn.execute("SELECT id FROM billing_invoices WHERE stripe_invoice_id=?", (ref,)).fetchone()
        if row:
            inv_id = row[0]
        else:
            cur = conn.execute(
                """INSERT INTO billing_invoices
                   (trainer_id, client_id, subscription_id, stripe_invoice_id, amount_cents, currency,
                    status, period_start, period_end, paid_at, created_at, kind, invoice_number,
                    due_date, notes, description, amount_paid_cents, subtotal_cents, discount_cents,
                    tax_rate_percent, tax_label, tax_number, tax_inclusive, tax_cents,
                    seller_name, seller_email, seller_phone, seller_address)
                   VALUES (?, ?, ?, ?, ?, 'cad', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, 0, ?, ?, ?, ?, ?)""",
                (
                    trainer_id, client_id, subscription_id, ref, amount_cents, status,
                    period_start, period_end, paid_at, created_at, kind, invoice_number,
                    due_date, notes, description, paid_cents, subtotal_cents, tax_rate,
                    tax_label, seller[5], tax_cents, seller[0], seller[1], seller[2], seller[3],
                ),
            )
            inv_id = cur.lastrowid
            for desc, qty, unit, amount, lkind in lines:
                conn.execute(
                    """INSERT INTO invoice_line_items (invoice_id, description, quantity, unit_amount_cents, amount_cents, kind)
                       VALUES (?, ?, ?, ?, ?, ?)""",
                    (inv_id, desc, qty, unit, amount, lkind),
                )
        return inv_id

    inv1 = ensure_invoice(
        "seed-inv-paid-1", subscription_id=sub_id, amount_cents=22680, paid_cents=22680,
        status="paid", kind="subscription", invoice_number="INV-0001",
        due_date=(today - timedelta(days=25)).isoformat(),
        created_at=(today - timedelta(days=30)).strftime("%Y-%m-%d %H:%M:%S"),
        paid_at=(today - timedelta(days=24)).strftime("%Y-%m-%d %H:%M:%S"),
        description="Monthly coaching — previous cycle", notes="Paid by e-transfer",
        subtotal_cents=21600, tax_label="GST", tax_rate=5.0, tax_cents=1080,
        lines=[("Monthly coaching — 2x/week", 1, 21600, 21600, "subscription")],
        period_start=(today - timedelta(days=35)).isoformat(),
        period_end=(today - timedelta(days=5)).isoformat(),
    )
    inv2 = ensure_invoice(
        "seed-inv-partial-2", subscription_id=sub_id, amount_cents=8400, paid_cents=4000,
        status="partial", kind="manual", invoice_number="INV-0002",
        due_date=(today + timedelta(days=7)).isoformat(),
        created_at=(today - timedelta(days=4)).strftime("%Y-%m-%d %H:%M:%S"),
        paid_at=None,
        description="InBody scan + program review", notes="Partial payment received in cash",
        subtotal_cents=8000, tax_label="GST", tax_rate=5.0, tax_cents=400,
        lines=[("InBody scan + program review", 1, 8000, 8000, "ad_hoc")],
    )
    inv3 = ensure_invoice(
        "seed-inv-overdue-3", subscription_id=None, amount_cents=12600, paid_cents=0,
        status="overdue", kind="manual", invoice_number="INV-0003",
        due_date=(today - timedelta(days=9)).isoformat(),
        created_at=(today - timedelta(days=19)).strftime("%Y-%m-%d %H:%M:%S"),
        paid_at=None,
        description="Extra 1:1 session pack", notes="Reminder sent",
        subtotal_cents=12000, tax_label="GST", tax_rate=5.0, tax_cents=600,
        lines=[("Extra 1:1 session pack", 2, 6000, 12000, "ad_hoc")],
    )

    def ensure_payment(ref, invoice_id, amount, method, note, paid_at, subscription_id):
        if conn.execute(
            "SELECT 1 FROM billing_payments WHERE trainer_id=? AND client_id=? AND note=? AND amount_cents=?",
            (trainer_id, client_id, ref, amount),
        ).fetchone():
            return
        conn.execute(
            """INSERT INTO billing_payments
               (trainer_id, client_id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at)
               VALUES (?, ?, ?, ?, ?, 'cad', ?, ?, ?)""",
            (trainer_id, client_id, subscription_id, invoice_id, amount, method, ref, paid_at),
        )

    ensure_payment(
        "e-transfer — monthly coaching", inv1, 22680, "etransfer",
        "e-transfer — monthly coaching", (today - timedelta(days=24)).strftime("%Y-%m-%d %H:%M:%S"), sub_id,
    )
    ensure_payment(
        "cash partial payment — InBody scan", inv2, 4000, "cash",
        "cash partial payment — InBody scan", (today - timedelta(days=3)).strftime("%Y-%m-%d %H:%M:%S"), sub_id,
    )
    ensure_payment(
        "credit from missed session", None, 2500, "etransfer",
        "credit from missed session", (today - timedelta(days=1)).strftime("%Y-%m-%d %H:%M:%S"), sub_id,
    )
    return sub_id


def seed_notes(conn, trainer_id, client_id, coaching, today):
    notes = [
        ("Initial consult — goals: strength + fat loss, 3x/week. No current injuries; mild left knee discomfort with deep squats.", 29),
        ("Movement screen — good hip mobility. Cue knees out on squats and brace before each rep.", 21),
        ("Week 6 check-in — bench e1RM up ~12 lb, body weight trending down slowly. Keep protein high.", 6),
    ]
    for body, days_ago in notes:
        if not conn.execute(
            "SELECT 1 FROM trainer_client_notes WHERE workspace_id=? AND client_id=? AND body=?",
            (coaching, client_id, body),
        ).fetchone():
            conn.execute(
                "INSERT INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
                (coaching, client_id, trainer_id, body, (today - timedelta(days=days_ago)).strftime("%Y-%m-%d %H:%M:%S")),
            )


def ensure_goal(conn, coaching, client_id, trainer_id, today, *, title, category, metric_type,
                exercise_name=None, start_value, target_value=None, range_low=None, range_high=None,
                unit=None, start_days_ago=70, target_days_ahead=30, status="active",
                completed_days_ago=None, achieved_value=None, notes=None, rep_target=None):
    ex_id = None
    if exercise_name:
        row = conn.execute("SELECT id FROM exercises WHERE name=? COLLATE NOCASE", (exercise_name,)).fetchone()
        ex_id = row[0] if row else None
    row = conn.execute(
        "SELECT id FROM client_goals WHERE workspace_id=? AND client_id=? AND title=?",
        (coaching, client_id, title),
    ).fetchone()
    start_date = (today - timedelta(days=start_days_ago)).isoformat()
    target_date = (today + timedelta(days=target_days_ahead)).isoformat()
    completed_at = (
        (today - timedelta(days=completed_days_ago)).strftime("%Y-%m-%d %H:%M:%S")
        if completed_days_ago is not None else None
    )
    if row:
        gid = row[0]
        conn.execute(
            """UPDATE client_goals SET category=?, metric_type=?, exercise_id=?, exercise_name=?, rep_target=?,
                   start_value=?, target_value=?, range_low=?, range_high=?, tolerance_percent=10.0,
                   unit=?, start_date=?, target_date=?, status=?, completed_at=?, achieved_value=?, notes=?,
                   updated_at=datetime('now') WHERE id=?""",
            (category, metric_type, ex_id, exercise_name, rep_target, start_value, target_value,
             range_low, range_high, unit, start_date, target_date, status, completed_at,
             achieved_value, notes, gid),
        )
        return gid
    cur = conn.execute(
        """INSERT INTO client_goals
           (workspace_id, client_id, created_by, title, category, metric_type, exercise_id, exercise_name,
            rep_target, start_value, target_value, range_low, range_high, tolerance_percent, unit,
            start_date, target_date, status, completed_at, achieved_value, notes)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 10.0, ?, ?, ?, ?, ?, ?, ?)""",
        (coaching, client_id, trainer_id, title, category, metric_type, ex_id, exercise_name,
         rep_target, start_value, target_value, range_low, range_high, unit, start_date,
         target_date, status, completed_at, achieved_value, notes),
    )
    return cur.lastrowid


def seed_goals(conn, coaching, client_id, trainer_id, today):
    g1 = ensure_goal(
        conn, coaching, client_id, trainer_id, today,
        title="Bench Press 225 lb (e1RM)", category="strength", metric_type="exercise_e1rm",
        exercise_name="Bench Press", start_value=185.0, target_value=225.0, unit="lb",
        start_days_ago=70, target_days_ahead=35, notes="Add load when all top sets hit 6 reps.",
    )
    g2 = ensure_goal(
        conn, coaching, client_id, trainer_id, today,
        title="Back Squat 315 lb", category="strength", metric_type="exercise_max_weight",
        exercise_name="Back Squat", start_value=215.0, target_value=315.0, unit="lb",
        start_days_ago=70, target_days_ahead=45,
    )
    ensure_goal(
        conn, coaching, client_id, trainer_id, today,
        title="Deadlift 405 lb", category="strength", metric_type="exercise_max_weight",
        exercise_name="Deadlift", start_value=275.0, target_value=405.0, unit="lb",
        start_days_ago=70, target_days_ahead=60,
    )
    ensure_goal(
        conn, coaching, client_id, trainer_id, today,
        title="Body weight 178–183 lb", category="body", metric_type="body_weight",
        start_value=193.0, range_low=178.0, range_high=183.0, unit="lb",
        start_days_ago=75, target_days_ahead=30,
    )
    ensure_goal(
        conn, coaching, client_id, trainer_id, today,
        title="Body fat 18%", category="body", metric_type="body_fat",
        start_value=26.0, target_value=18.0, unit="%",
        start_days_ago=75, target_days_ahead=60,
    )
    ensure_goal(
        conn, coaching, client_id, trainer_id, today,
        title="Body weight under 195 lb", category="body", metric_type="body_weight",
        start_value=199.0, target_value=195.0, unit="lb",
        start_days_ago=140, target_days_ahead=-60, status="completed",
        completed_days_ago=48, achieved_value=194.2,
    )

    if not conn.execute(
        "SELECT 1 FROM goal_milestones WHERE goal_id=? AND milestone=50", (g1,)
    ).fetchone():
        conn.execute("INSERT INTO goal_milestones (goal_id, milestone) VALUES (?, 50)", (g1,))
    return g1, g2


def seed_body_data(conn, client_id, trainer_id, today, photo_dir, db_dir):
    weights = [
        (84, 193.0, 26.0), (77, 192.2, 25.7), (70, 191.6, 25.4), (63, 190.8, 25.1),
        (56, 190.1, 24.8), (49, 189.4, 24.5), (42, 188.8, 24.2), (35, 188.1, 23.9),
        (28, 187.6, 23.6), (21, 187.1, 23.4), (14, 186.7, 23.2), (7, 186.2, 22.9),
        (1, 185.8, 22.6),
    ]
    for days_ago, weight, bf in weights:
        recorded = (today - timedelta(days=days_ago)).isoformat()
        if not conn.execute(
            "SELECT 1 FROM body_metrics WHERE user_id=? AND recorded_on=?", (client_id, recorded)
        ).fetchone():
            conn.execute(
                """INSERT INTO body_metrics (user_id, recorded_on, weight, weight_unit, body_fat, notes, created_by)
                   VALUES (?, ?, ?, 'lb', ?, ?, ?)""",
                (client_id, recorded, weight, bf,
                 "Morning weigh-in" if days_ago % 14 == 0 else None,
                 client_id if days_ago % 2 == 0 else trainer_id),
            )

    scans = [
        (90, 194.0, 25.8, 137.2, 50.1, 7.1, 1.2, 1.21, 0.3, 0.5, "Baseline DEXA scan"),
        (14, 188.5, 23.1, 139.0, 43.5, 7.2, 1.0, 1.23, 0.4, 0.6, "Follow-up: lean mass up, fat mass down"),
    ]
    for days_ago, weight, bf, lean, fat, bmc, vat, bmd, t, z, notes in scans:
        scan_date = (today - timedelta(days=days_ago)).isoformat()
        if not conn.execute(
            "SELECT 1 FROM dexa_scans WHERE user_id=? AND scan_date=?", (client_id, scan_date)
        ).fetchone():
            conn.execute(
                """INSERT INTO dexa_scans
                   (user_id, scan_date, weight, body_fat_pct, lean_mass, fat_mass, bmc, visceral_fat,
                    visceral_fat_unit, bone_density, t_score, z_score, mass_unit, source, raw_filename, notes)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'lb', ?, ?, ?, 'lb', 'DEXA CSV', ?, ?)""",
                (client_id, scan_date, weight, bf, lean, fat, bmc, vat, bmd, t, z,
                 f"dexa-{scan_date}.csv", notes),
            )

    photo_dir.mkdir(parents=True, exist_ok=True)
    photos = [
        (60, "Baseline front photo"),
        (30, "One month in — posture improving"),
        (2, "Current check-in photo"),
    ]
    for idx, (days_ago, notes) in enumerate(photos, start=1):
        filename = f"seed-client-{idx}.png"
        path = photo_dir / filename
        if not path.exists():
            path.write_bytes(make_png(24, 24, (40 + idx * 30, 90 + idx * 20, 160)))
        stored_path = os.path.join(os.environ.get("GYM_NOTE_PHOTO_DIR", "uploads/photos").rstrip("/"), filename)
        if not conn.execute(
            "SELECT 1 FROM progress_photos WHERE user_id=? AND file_path=?", (client_id, stored_path)
        ).fetchone():
            conn.execute(
                """INSERT INTO progress_photos (user_id, taken_on, file_path, content_type, notes, uploaded_by)
                   VALUES (?, ?, ?, 'image/png', ?, ?)""",
                (client_id, (today - timedelta(days=days_ago)).isoformat(), stored_path, notes, client_id),
            )


def make_png(width, height, rgb):
    raw = b"".join(b"\x00" + bytes(rgb) * width for _ in range(height))

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def ensure_template(conn, demo, workspace_id, owner_id, name, blocks, *, goal="custom", description="", level="beginner", duration_min=35, tags=""):
    if workspace_id is None:
        row = conn.execute(
            "SELECT id FROM workout_templates WHERE name=? AND workspace_id IS NULL AND user_id=? AND is_builtin=0",
            (name, owner_id),
        ).fetchone()
    else:
        row = conn.execute(
            "SELECT id FROM workout_templates WHERE name=? AND workspace_id=? AND is_builtin=0",
            (name, workspace_id),
        ).fetchone()
    if row:
        tid = row[0]
        conn.execute(
            "UPDATE workout_templates SET goal=?, description=?, level=?, duration_min=?, tags=?, archived_at=NULL WHERE id=?",
            (goal, description, level, duration_min, tags, tid),
        )
        conn.execute("DELETE FROM template_blocks WHERE template_id=?", (tid,))
    else:
        cur = conn.execute(
            """INSERT INTO workout_templates
               (user_id, workspace_id, name, goal, is_builtin, description, level, duration_min, tags)
               VALUES (?, ?, ?, ?, 0, ?, ?, ?, ?)""",
            (owner_id, workspace_id, name, goal, description, level, duration_min, tags),
        )
        tid = cur.lastrowid
    for idx, blk in enumerate(blocks):
        row = conn.execute(
            "SELECT id, muscle_group FROM exercises WHERE name=? COLLATE NOCASE", (blk["exercise_name"],)
        ).fetchone()
        eid, mg = (row[0], row[1]) if row else (None, None)
        conn.execute(
            """INSERT INTO template_blocks
               (template_id, exercise_id, exercise_name, muscle_group, block_type, default_sets, sort_order,
                target_reps, rest_sec, target_weight, notes, superset_group)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (tid, eid, blk["exercise_name"], mg, blk.get("block_type", "strength"),
             blk.get("default_sets", 3), idx + 1, blk.get("target_reps", ""),
             blk.get("rest_sec"), blk.get("target_weight", ""), blk.get("notes", ""),
             blk.get("superset_group")),
        )
    return tid


def seed_templates_and_programs(conn, demo, coaching, trainer_id, client_id, today):
    template_ids = {}
    for tpl in demo.TEMPLATES:
        template_ids[tpl["name"]] = demo.ensure_template(conn, coaching, trainer_id, tpl)

    personal_tpl = ensure_template(
        conn, demo, None, client_id, "My Home Workout",
        [
            {"exercise_name": "Push-Up", "block_type": "strength", "default_sets": 3, "target_reps": "10-15", "rest_sec": 60, "target_weight": "Bodyweight", "notes": "Elevate hands if needed."},
            {"exercise_name": "Walking Lunge", "block_type": "strength", "default_sets": 3, "target_reps": "10 / leg", "rest_sec": 60, "target_weight": "Bodyweight", "notes": "Long stride; tall chest."},
            {"exercise_name": "Plank", "block_type": "strength", "default_sets": 3, "target_reps": "45s", "rest_sec": 45, "target_weight": "Bodyweight", "notes": "Brace hard."},
        ],
        goal="full_body", description="Simple bodyweight session for days I can't get to the gym.",
        level="beginner", duration_min=25, tags="home, bodyweight",
    )
    for dow in (0, 3):
        conn.execute(
            "INSERT OR REPLACE INTO template_schedule (user_id, day_of_week, template_id) VALUES (?, ?, ?)",
            (client_id, dow, personal_tpl),
        )

    program_rows = []
    for prog in demo.PROGRAMS:
        pid, days = demo.ensure_program(conn, coaching, trainer_id, prog, template_ids)
        program_rows.append((pid, prog["name"], days))

    return template_ids, program_rows


def ensure_assignment(conn, trainer_id, client_id, workspace_id, template_id, scheduled_date,
                      notes, program_id=None, program_day_id=None):
    row = conn.execute(
        """SELECT id FROM workout_assignments
           WHERE trainer_id=? AND client_id=? AND template_id=? AND scheduled_date=? AND archived_at IS NULL""",
        (trainer_id, client_id, template_id, scheduled_date),
    ).fetchone()
    if row:
        return row[0], False
    cur = conn.execute(
        """INSERT INTO workout_assignments
           (trainer_id, client_id, template_id, scheduled_date, notes, workspace_id, program_id, program_day_id)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
        (trainer_id, client_id, template_id, scheduled_date, notes, workspace_id, program_id, program_day_id),
    )
    return cur.lastrowid, True


BASE_WEIGHTS = {
    "Back Squat": 215.0, "Bench Press": 165.0, "Bent Over Row": 135.0, "Deadlift": 275.0,
    "Overhead Press": 95.0, "Lat Pulldown": 120.0, "Front Squat": 155.0,
    "Romanian Deadlift": 185.0, "Bulgarian Split Squat": 40.0, "Leg Curl": 70.0,
    "Standing Calf Raise": 135.0, "Incline Dumbbell Press": 55.0, "Cable Fly": 30.0,
    "Seated Dumbbell Shoulder Press": 50.0, "Lateral Raise": 20.0,
    "Overhead Triceps Extension": 45.0, "Triceps Pushdown": 50.0, "Seated Cable Row": 130.0,
    "Face Pull": 45.0, "Dumbbell Curl": 30.0, "Hammer Curl": 30.0, "Leg Extension": 110.0,
    "Walking Lunge": 35.0, "Kettlebell Swing": 53.0,
}


def parse_reps(text):
    digits = ""
    for ch in text or "":
        if ch.isdigit():
            digits += ch
        elif digits:
            break
    return int(digits) if digits else None


def round_to_5(value):
    return float(round(value / 5.0) * 5)


def create_session_from_template(conn, trainer_id, client_id, template_id, session_date,
                                 title, progression_week, *, reviewed, feedback_shared=True,
                                 grade=None, created_by=None, subscription_id=None,
                                 notes=None, coaching_week_label=None):
    existing = conn.execute(
        "SELECT id FROM sessions WHERE user_id=? AND session_date=? AND title=?",
        (client_id, session_date.isoformat(), title),
    ).fetchone()
    if existing:
        return existing[0]

    rng = random.Random(f"{session_date.isoformat()}-{template_id}")
    blocks = conn.execute(
        """SELECT exercise_id, exercise_name, muscle_group, block_type, default_sets,
                  target_reps, superset_group
           FROM template_blocks WHERE template_id=? ORDER BY sort_order, id""",
        (template_id,),
    ).fetchall()
    is_conditioning = any(b[3] == "conditioning" for b in blocks)
    goal = "cardio" if is_conditioning else "full_body"
    duration = rng.randint(38, 58) * 60
    start_dt = datetime.combine(session_date, time(rng.choice([7, 12, 17]), rng.choice([0, 15, 30, 45])))
    created_at = start_dt.strftime("%Y-%m-%d %H:%M:%S")
    finished_at = (start_dt + timedelta(seconds=duration)).strftime("%Y-%m-%d %H:%M:%S")
    reviewed_at = (start_dt + timedelta(days=1, hours=2)).strftime("%Y-%m-%d %H:%M:%S") if reviewed else None
    session_notes = notes or (f"{coaching_week_label} — felt good, bar speed solid." if coaching_week_label else "Logged from the app.")
    cur = conn.execute(
        """INSERT INTO sessions
           (user_id, created_by, title, notes, created_at, subscription_id, session_date, weight_unit,
            readiness_sleep, readiness_energy, readiness_stress, readiness_mood, goal,
            post_rpe, post_feeling, duration_seconds, finished_at, reviewed_at, reviewed_by,
            grade, feedback_shared)
           VALUES (?, ?, ?, ?, ?, ?, ?, 'lb', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
        (
            client_id, created_by or client_id, title, session_notes, created_at,
            subscription_id, session_date.isoformat(),
            rng.randint(3, 5), rng.randint(3, 5), rng.randint(1, 3), rng.randint(3, 5),
            goal, rng.randint(7, 9), rng.randint(3, 5), duration, finished_at,
            reviewed_at, trainer_id if reviewed else None, grade if reviewed else None,
            1 if (reviewed and feedback_shared) else 0,
        ),
    )
    session_id = cur.lastrowid
    scale = 1.0 + 0.03 * progression_week
    for sort_idx, (ex_id, ex_name, muscle_group, block_type, default_sets, target_reps, superset_group) in enumerate(blocks, start=1):
        cur = conn.execute(
            """INSERT INTO blocks
               (session_id, exercise_name, block_type, notes, sort_order, exercise_id, muscle_group,
                weight_unit, superset_group)
               VALUES (?, ?, ?, ?, ?, ?, ?, 'lb', ?)""",
            (session_id, ex_name, block_type, None, sort_idx, ex_id, muscle_group,
             str(superset_group) if superset_group is not None else None),
        )
        block_id = cur.lastrowid
        base = BASE_WEIGHTS.get(ex_name)
        reps = parse_reps(target_reps)
        is_cardio = block_type == "conditioning" or ex_name in ("Assault Bike",)
        timing_ex = ex_name in ("Plank", "Dead Bug", "Hanging Leg Raise")
        warmup_done = False
        total_sets = int(default_sets or 3)
        for set_no in range(1, total_sets + 1):
            weight = None
            reps_val = reps
            duration_sec = None
            calories = None
            if base is not None:
                if not warmup_done and ex_name in ("Back Squat", "Bench Press", "Deadlift", "Front Squat") and set_no == 1:
                    weight = round_to_5(base * 0.5)
                    reps_val = max(5, (reps or 5))
                    set_type = "warmup"
                    warmup_done = True
                else:
                    weight = round_to_5(base * scale * (1.0 + 0.01 * (set_no - 1)))
                    set_type = "working"
                    if reps is not None:
                        reps_val = reps if set_no < total_sets else max(1, reps - 1)
            else:
                set_type = "working"
                if timing_ex:
                    if reps is not None:
                        reps_val = reps
                    else:
                        duration_sec = 45 if ex_name == "Plank" else 30
                        reps_val = None
                elif is_cardio:
                    duration_sec = 20 if ex_name == "Assault Bike" else 30
                    calories = 8 + set_no
                    reps_val = reps
                else:
                    reps_val = reps or 10
            completed = 1
            if set_no == total_sets and rng.random() < 0.05:
                completed = 0
            conn.execute(
                """INSERT INTO sets
                   (block_id, set_number, weight, reps, duration_sec, calories, completed, set_type)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
                (block_id, set_no, weight, reps_val, duration_sec, calories, completed, set_type),
            )
    return session_id


def seed_training_history(conn, coaching, trainer_id, client_id, sub_id, template_ids, program_rows, today):
    start_today_week = monday_of(today)
    hist_ppl_start = start_today_week - timedelta(weeks=8)
    hist_strength_start = start_today_week - timedelta(weeks=3)
    earliest_start = hist_ppl_start

    prog_by_name = {name: (pid, days) for pid, name, days in program_rows}

    def seed_program_history(prog_name, start_monday, *, completed_week4_all=True):
        pid, days = prog_by_name[prog_name]
        for day_id, week_num, dow, tid, dnotes in days:
            sched = start_monday + timedelta(days=(week_num - 1) * 7 + dow)
            if sched > today:
                continue
            notes = f"{prog_name} · Week {week_num}" + (f" · {dnotes}" if dnotes else "")
            aid, _ = ensure_assignment(conn, trainer_id, client_id, coaching, tid, sched.isoformat(), notes, pid, day_id)
            tpl_name = conn.execute("SELECT name FROM workout_templates WHERE id=?", (tid,)).fetchone()[0]
            skip_completion = (prog_name == "4-Week Strength Foundation" and week_num == 4 and dow == 4)
            if skip_completion:
                continue
            progression_week = max(0, (sched - earliest_start).days // 7)
            reviewed = (today - sched).days > 3
            if prog_name == "4-Week Strength Foundation" and week_num == 4 and dow == 2:
                reviewed = False
            grade = None
            if reviewed:
                grade = ["excellent", "good", "good", "needs_improvement"][(week_num + dow) % 4]
            sub_link = sub_id if (sched >= start_today_week and sched <= today) else None
            title = f"{tpl_name} — Week {week_num}"
            sid = create_session_from_template(
                conn, trainer_id, client_id, tid, sched, title, progression_week,
                reviewed=reviewed, feedback_shared=(week_num + dow) % 7 != 0,
                grade=grade, created_by=client_id, subscription_id=sub_link,
                coaching_week_label=f"Week {week_num}",
            )
            conn.execute(
                "UPDATE workout_assignments SET completed_session_id=?, completed_at=? WHERE id=?",
                (sid, (sched + timedelta(hours=18)).strftime("%Y-%m-%d %H:%M:%S"), aid),
            )

    seed_program_history("4-Week Push Pull Legs Hypertrophy", hist_ppl_start)
    seed_program_history("4-Week Strength Foundation", hist_strength_start)

    # Upcoming program assignment starting next Monday
    delta = (7 - today.weekday()) % 7
    next_monday = today + timedelta(days=delta if delta else 7)
    pid, days = prog_by_name["4-Week Strength Foundation"]
    upcoming_count = 0
    for day_id, week_num, dow, tid, dnotes in days:
        sched = next_monday + timedelta(days=(week_num - 1) * 7 + dow)
        notes = f"4-Week Strength Foundation · Week {week_num}" + (f" · {dnotes}" if dnotes else "")
        _, created = ensure_assignment(conn, trainer_id, client_id, coaching, tid, sched.isoformat(), notes, pid, day_id)
        if created:
            upcoming_count += 1

    # Standalone extra sessions (unlinked to assignments)
    extras = [
        (hist_ppl_start + timedelta(days=4), "Push Hypertrophy", 4, True, True, "good"),
        (hist_strength_start + timedelta(days=10), "Pull Hypertrophy", 5, True, True, "excellent"),
        (hist_strength_start + timedelta(days=9), "Leg Hypertrophy", 6, True, True, "good"),
        (hist_strength_start + timedelta(days=20), "Mobility & Recovery", 7, True, True, "good"),
    ]
    extra_ids = []
    for sched, tpl_name, prog_week, reviewed, shared, grade in extras:
        if sched > today:
            continue
        tid = template_ids[tpl_name]
        sid = create_session_from_template(
            conn, trainer_id, client_id, tid, sched, tpl_name, prog_week,
            reviewed=reviewed, feedback_shared=shared, grade=grade,
            created_by=client_id,
        )
        extra_ids.append(sid)

    # Today's session — unreviewed so coach Reviews has a pending item
    conditioning_tid = template_ids["Conditioning & Core"]
    today_sid = create_session_from_template(
        conn, trainer_id, client_id, conditioning_tid, today, "Conditioning & Core", 8,
        reviewed=False, feedback_shared=False, created_by=client_id,
        notes="Short conditioning finisher — felt strong.",
    )

    # Archived old session
    archived_date = start_today_week - timedelta(weeks=10, days=-1)
    archived_tid = template_ids["Leg Hypertrophy"]
    archived_sid = create_session_from_template(
        conn, trainer_id, client_id, archived_tid, archived_date, "Leg Hypertrophy (archived)", 0,
        reviewed=True, feedback_shared=True, grade="good", created_by=client_id,
    )
    conn.execute("UPDATE sessions SET archived_at=datetime('now') WHERE id=?", (archived_sid,))

    # One reviewed session with private coach feedback
    private_row = conn.execute(
        """SELECT id FROM sessions
           WHERE user_id=? AND reviewed_at IS NOT NULL AND feedback_shared=0 ORDER BY id DESC LIMIT 1""",
        (client_id,),
    ).fetchone()
    private_sid = private_row[0] if private_row else None

    seed_feedback(conn, trainer_id, client_id, today, private_sid, today_sid)
    seed_checkin_extras(conn, client_id)
    return upcoming_count, today_sid


def seed_feedback(conn, trainer_id, client_id, today, private_sid, today_sid):
    rows = conn.execute(
        """SELECT id, user_id, title, session_date, created_by, feedback_shared, reviewed_at
           FROM sessions WHERE user_id=? AND archived_at IS NULL ORDER BY session_date, id""",
        (client_id,),
    ).fetchall()
    for idx, (sid, _uid, title, session_date, _cb, shared, reviewed_at) in enumerate(rows):
        if reviewed_at and idx % 3 == 0:
            body = (
                "Great session — bar speed looked strong. Keep the same load next week and focus on bracing before each rep."
                if idx % 2 == 0 else
                "Solid work. Add 5 lb to the top set next time if the last rep still feels crisp."
            )
            if not conn.execute(
                "SELECT 1 FROM session_comments WHERE session_id=? AND author_id=? AND body=?", (sid, trainer_id, body)
            ).fetchone():
                conn.execute(
                    "INSERT INTO session_comments (session_id, author_id, body, created_at) VALUES (?, ?, ?, ?)",
                    (sid, trainer_id, body, f"{session_date} 10:30:00"),
                )
            if idx == 0 and not conn.execute(
                "SELECT 1 FROM session_comments WHERE session_id=? AND author_id=?", (sid, client_id)
            ).fetchone():
                conn.execute(
                    "INSERT INTO session_comments (session_id, author_id, body, created_at) VALUES (?, ?, ?, ?)",
                    (sid, client_id, "Thanks coach — felt much smoother this week!", f"{session_date} 12:10:00"),
                )
    if private_sid:
        body = "Private coach note: left knee tracking slightly inward on heavy squats — watch on video next session."
        if not conn.execute(
            "SELECT 1 FROM session_comments WHERE session_id=? AND author_id=? AND body=?", (private_sid, trainer_id, body)
        ).fetchone():
            conn.execute(
                "INSERT INTO session_comments (session_id, author_id, body) VALUES (?, ?, ?)",
                (private_sid, trainer_id, body),
            )
    if today_sid:
        sample = conn.execute(
            "SELECT id FROM sessions WHERE user_id=? AND archived_at IS NULL AND id != ? ORDER BY session_date DESC LIMIT 1",
            (client_id, today_sid),
        ).fetchone()
        if sample:
            b = conn.execute(
                "SELECT id FROM blocks WHERE session_id=? ORDER BY sort_order LIMIT 1", (sample[0],)
            ).fetchone()
            if b and not conn.execute(
                "SELECT 1 FROM session_item_comments WHERE session_id=? AND block_id=? AND author_id=?",
                (sample[0], b[0], trainer_id),
            ).fetchone():
                conn.execute(
                    "INSERT INTO session_item_comments (session_id, block_id, author_id, body) VALUES (?, ?, ?, ?)",
                    (sample[0], b[0], trainer_id, "Nice depth on these — try pausing 1 second at the bottom next week."),
                )
            if b:
                s = conn.execute(
                    "SELECT id FROM sets WHERE block_id=? ORDER BY set_number LIMIT 1", (b[0],)
                ).fetchone()
                if s and not conn.execute(
                    "SELECT 1 FROM session_item_comments WHERE session_id=? AND set_id=? AND author_id=?",
                    (sample[0], s[0], client_id),
                ).fetchone():
                    conn.execute(
                        "INSERT INTO session_item_comments (session_id, set_id, author_id, body) VALUES (?, ?, ?, ?)",
                        (sample[0], s[0], client_id, "This set felt the strongest."),
                    )


def seed_checkin_extras(conn, client_id):
    sessions = conn.execute(
        """SELECT id, session_date FROM sessions
           WHERE user_id=? AND archived_at IS NULL ORDER BY session_date DESC LIMIT 4""",
        (client_id,),
    ).fetchall()
    extras = [
        (2, 3, 1, None),
        (3, 2, 2, "left knee"),
        (2, 2, 1, None),
        (1, 4, 1, None),
    ]
    for (sid, _), (fatigue, work, pain, loc) in zip(sessions, extras):
        if not conn.execute("SELECT 1 FROM session_checkin_extras WHERE session_id=?", (sid,)).fetchone():
            conn.execute(
                """INSERT INTO session_checkin_extras (session_id, fatigue, work_stress, pain_severity, pain_location)
                   VALUES (?, ?, ?, ?, ?)""",
                (sid, fatigue, work, pain, loc),
            )


def ensure_slot(conn, trainer_id, starts_local_date, hhmm, duration_min=60, capacity=2,
                source="availability", status="open"):
    starts_at = local_to_utc_naive(starts_local_date, hhmm)
    row = conn.execute(
        "SELECT id FROM trainer_slots WHERE trainer_id=? AND starts_at=?", (trainer_id, starts_at)
    ).fetchone()
    if row:
        slot_id = row[0]
        conn.execute(
            "UPDATE trainer_slots SET capacity=MAX(capacity, ?), status=?, recurring_series_id=COALESCE(recurring_series_id, recurring_series_id) WHERE id=?",
            (capacity, status, slot_id),
        )
        return slot_id
    end_dt = datetime.strptime(starts_at, "%Y-%m-%dT%H:%M:%S") + timedelta(minutes=duration_min)
    ends_at = end_dt.strftime("%Y-%m-%dT%H:%M:%S")
    cur = conn.execute(
        """INSERT INTO trainer_slots (trainer_id, starts_at, ends_at, capacity, status, source)
           VALUES (?, ?, ?, ?, ?, ?)""",
        (trainer_id, starts_at, ends_at, capacity, status, source),
    )
    return cur.lastrowid


def ensure_booking(conn, slot_id, client_id, subscription_id, status, *, recurring_series_id=None,
                   cancel_reason=None, canceled_by=None, late_cancel=0, cancel_scope="this",
                   reschedule_scope="this"):
    row = conn.execute(
        "SELECT id FROM slot_bookings WHERE slot_id=? AND client_id=?",
        (slot_id, client_id),
    ).fetchone()
    if row:
        return row[0]
    cur = conn.execute(
        """INSERT INTO slot_bookings
           (slot_id, client_id, subscription_id, status, recurring_series_id, cancel_reason,
            canceled_by, late_cancel, cancel_scope, reschedule_scope)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
        (slot_id, client_id, subscription_id, status, recurring_series_id, cancel_reason,
         canceled_by, late_cancel, cancel_scope, reschedule_scope),
    )
    return cur.lastrowid


def seed_scheduling(conn, trainer_id, client_id, sub_id, today):
    # Weekly working hours rules
    for dow in range(5):
        if not conn.execute(
            "SELECT 1 FROM trainer_availability WHERE trainer_id=? AND day_of_week=? AND start_time='06:00' AND end_time='12:00'",
            (trainer_id, dow),
        ).fetchone():
            conn.execute(
                """INSERT INTO trainer_availability
                   (trainer_id, day_of_week, start_time, end_time, slot_minutes, capacity)
                   VALUES (?, ?, '06:00', '12:00', 60, 2)""",
                (trainer_id, dow),
            )
    if not conn.execute(
        "SELECT 1 FROM trainer_availability WHERE trainer_id=? AND day_of_week=5 AND start_time='08:00'",
        (trainer_id,),
    ).fetchone():
        conn.execute(
            """INSERT INTO trainer_availability
               (trainer_id, day_of_week, start_time, end_time, slot_minutes, capacity)
               VALUES (?, 5, '08:00', '12:00', 60, 2)""",
            (trainer_id,),
        )
    if not conn.execute(
        "SELECT 1 FROM trainer_availability WHERE trainer_id=? AND day_of_week=6 AND start_time='09:00'",
        (trainer_id,),
    ).fetchone():
        conn.execute(
            """INSERT INTO trainer_availability
               (trainer_id, day_of_week, start_time, end_time, slot_minutes, capacity)
               VALUES (?, 6, '09:00', '11:00', 60, 2)""",
            (trainer_id,),
        )

    # Generate open slots for today through the next 12 days.
    for offset in range(0, 13):
        d = today + timedelta(days=offset)
        if offset == 0:
            for hhmm in ("08:00", "10:00", "17:00"):
                ensure_slot(conn, trainer_id, d, hhmm, 60, 2)
        elif d.weekday() < 5:
            for hhmm in ("06:00", "08:00", "10:00"):
                ensure_slot(conn, trainer_id, d, hhmm, 60, 2)
        elif d.weekday() == 5:
            for hhmm in ("08:00", "10:00"):
                ensure_slot(conn, trainer_id, d, hhmm, 60, 2)
        elif d.weekday() == 6:
            for hhmm in ("09:00", "10:00"):
                ensure_slot(conn, trainer_id, d, hhmm, 60, 2)

    delta = (7 - today.weekday()) % 7
    next_monday = today + timedelta(days=delta if delta else 7)
    next_wednesday = next_monday + timedelta(days=2)
    next_friday = next_monday + timedelta(days=4)

    confirmed_slot = ensure_slot(conn, trainer_id, next_monday, "08:00", 60, 2)
    ensure_booking(conn, confirmed_slot, client_id, sub_id, "confirmed")
    pending_slot = ensure_slot(conn, trainer_id, next_wednesday, "08:00", 60, 2)
    ensure_booking(conn, pending_slot, client_id, sub_id, "pending_approval")
    ensure_slot(conn, trainer_id, next_friday, "10:00", 60, 2)

    # Recurring weekly group series (Tuesdays 18:00) with 8 occurrences
    tuesday = today + timedelta(days=(1 - today.weekday()) % 7 or 7)
    series_row = conn.execute(
        """SELECT id FROM recurring_series
           WHERE trainer_id=? AND day_of_week=1 AND start_time='18:00' AND duration_min=60 AND capacity=4""",
        (trainer_id,),
    ).fetchone()
    if series_row:
        series_id = series_row[0]
    else:
        cur = conn.execute(
            """INSERT INTO recurring_series
               (trainer_id, day_of_week, start_time, duration_min, capacity, start_date, end_date, active)
               VALUES (?, 1, '18:00', 60, 4, ?, ?, 1)""",
            (trainer_id, (today - timedelta(days=14)).isoformat(), (today + timedelta(days=70)).isoformat()),
        )
        series_id = cur.lastrowid
    if not conn.execute(
        "SELECT 1 FROM recurring_series_participants WHERE series_id=? AND client_id=?",
        (series_id, client_id),
    ).fetchone():
        conn.execute(
            "INSERT INTO recurring_series_participants (series_id, client_id, subscription_id) VALUES (?, ?, ?)",
            (series_id, client_id, sub_id),
        )
    for week in range(8):
        d = tuesday + timedelta(weeks=week)
        slot_id = ensure_slot(conn, trainer_id, d, "18:00", 60, 4, source="recurring")
        conn.execute(
            "UPDATE trainer_slots SET recurring_series_id=? WHERE id=? AND recurring_series_id IS NULL",
            (series_id, slot_id),
        )
        ensure_booking(conn, slot_id, client_id, sub_id, "confirmed", recurring_series_id=series_id)

    return {
        "confirmed_starts_at": local_to_utc_naive(next_monday, "08:00"),
        "pending_starts_at": local_to_utc_naive(next_wednesday, "08:00"),
        "pending_slot_id": pending_slot,
        "confirmed_slot_id": confirmed_slot,
        "series_id": series_id,
        "tuesday": tuesday,
        "next_monday": next_monday,
        "next_wednesday": next_wednesday,
        "next_friday": next_friday,
    }


INTAKE_DEFAULTS = [
    (
        "New Client Intake", "intake", "Background, goals and training preferences.",
        [
            ("Full name", "text", "", 1, ""),
            ("Date of birth", "date", "", 0, ""),
            ("Phone number", "text", "", 0, ""),
            ("Emergency contact name and phone", "text", "", 1, ""),
            ("Primary fitness goal", "textarea", "", 1, ""),
            ("Current or past injuries / medical conditions", "textarea", "", 0, ""),
            ("Exercise experience", "single_choice", "Beginner\nIntermediate\nAdvanced", 1, ""),
            ("How many days per week can you train?", "single_choice", "2\n3\n4\n5+", 1, ""),
            ("Anything else your coach should know?", "textarea", "", 0, ""),
        ],
    ),
    (
        "PAR-Q+ Health Screening", "parq", "Standard physical activity readiness questionnaire.",
        [
            ("Has your doctor ever said that you have a heart condition or that you should only do physical activity recommended by a doctor?", "yes_no", "", 1, ""),
            ("Do you feel pain in your chest when you do physical activity?", "yes_no", "", 1, ""),
            ("In the past month, have you had chest pain when you were not doing physical activity?", "yes_no", "", 1, ""),
            ("Do you lose your balance because of dizziness, or do you ever lose consciousness?", "yes_no", "", 1, ""),
            ("Do you have a bone or joint problem that could be made worse by a change in your physical activity?", "yes_no", "", 1, ""),
            ("Is your doctor currently prescribing drugs for your blood pressure or a heart condition?", "yes_no", "", 1, ""),
            ("Do you know of any other reason why you should not do physical activity?", "yes_no", "", 1, ""),
            ("If you answered YES to any question, please explain.", "textarea", "", 0, ""),
        ],
    ),
    (
        "Liability Waiver & Consent", "waiver", "Informed consent and acknowledgment of exercise risk.",
        [
            ("I confirm the information I have provided is accurate and complete.", "checkbox", "", 1, ""),
            ("I understand that exercise involves risks and I voluntarily accept them.", "checkbox", "", 1, ""),
            ("I consent to participate in a fitness program and to receive coaching.", "checkbox", "", 1, ""),
            ("Signature (type your full name)", "signature", "", 1, ""),
            ("Date", "date", "", 1, ""),
        ],
    ),
]


def seed_intake(conn, coaching, trainer_id, client_id, today):
    form_ids = {}
    for name, kind, description, questions in INTAKE_DEFAULTS:
        row = conn.execute(
            "SELECT id FROM intake_forms WHERE workspace_id=? AND name=? AND archived_at IS NULL",
            (coaching, name),
        ).fetchone()
        if row:
            form_ids[name] = row[0]
            continue
        cur = conn.execute(
            "INSERT INTO intake_forms (workspace_id, trainer_id, name, description, kind) VALUES (?, ?, ?, ?, ?)",
            (coaching, trainer_id, name, description, kind),
        )
        fid = cur.lastrowid
        form_ids[name] = fid
        for idx, (label, qt, options, required, help_text) in enumerate(questions, start=1):
            conn.execute(
                """INSERT INTO intake_form_questions
                   (form_id, label, question_type, options, required, help_text, sort_order)
                   VALUES (?, ?, ?, ?, ?, ?, ?)""",
                (fid, label, qt, options, required, help_text, idx),
            )

    def ensure_assignment(form_name, status, due_days, submitted_days=None, reviewed_days=None, coach_note=""):
        fid = form_ids[form_name]
        row = conn.execute(
            "SELECT id FROM intake_assignments WHERE form_id=? AND client_id=?", (fid, client_id)
        ).fetchone()
        if row:
            return row[0]
        cur = conn.execute(
            """INSERT INTO intake_assignments
               (form_id, trainer_id, client_id, workspace_id, status, due_date, assigned_at,
                submitted_at, reviewed_at, reviewed_by, coach_note)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (
                fid, trainer_id, client_id, coaching, status,
                (today + timedelta(days=due_days)).isoformat(),
                (today - timedelta(days=12)).strftime("%Y-%m-%d %H:%M:%S"),
                (today - timedelta(days=submitted_days)).strftime("%Y-%m-%d %H:%M:%S") if submitted_days is not None else None,
                (today - timedelta(days=reviewed_days)).strftime("%Y-%m-%d %H:%M:%S") if reviewed_days is not None else None,
                trainer_id if reviewed_days is not None else None,
                coach_note,
            ),
        )
        return cur.lastrowid

    a1 = ensure_assignment("New Client Intake", "reviewed", -5, submitted_days=10, reviewed_days=8,
                           coach_note="Great background info — cleared for all movements. Watch left knee on deep squats.")
    a2 = ensure_assignment("PAR-Q+ Health Screening", "submitted", -2, submitted_days=2)
    ensure_assignment("Liability Waiver & Consent", "pending", 5)

    answers = {
        "New Client Intake": [
            "Test Client", "1992-04-18", "+1 555-0101",
            "Jordan Rivera — +1 555-0199",
            "Build strength and confidence, lose body fat, bench 225 lb.",
            "Mild left knee discomfort on deep squats; no major injuries.",
            "Beginner", "3", "I travel occasionally for work and train at a commercial gym.",
        ],
        "PAR-Q+ Health Screening": [
            "No", "No", "No", "No", "Yes", "No", "No",
            "Yes — mild left knee discomfort with deep squats.",
        ],
    }
    for form_name, status_days in (("New Client Intake", a1), ("PAR-Q+ Health Screening", a2)):
        for idx, answer in enumerate(answers[form_name], start=1):
            qrow = conn.execute(
                "SELECT id FROM intake_form_questions WHERE form_id=? AND sort_order=?",
                (form_ids[form_name], idx),
            ).fetchone()
            if qrow and not conn.execute(
                "SELECT 1 FROM intake_answers WHERE assignment_id=? AND question_id=?",
                (status_days, qrow[0]),
            ).fetchone():
                conn.execute(
                    "INSERT INTO intake_answers (assignment_id, question_id, answer) VALUES (?, ?, ?)",
                    (status_days, qrow[0], answer),
                )
    return form_ids


def seed_notifications(conn, trainer_id, client_id, coaching, today, today_sid, scheduling_info, g1):
    def add(user_id, kind, title, body, actor_id=None, session_id=None, read=False, days_ago=0):
        if conn.execute(
            "SELECT 1 FROM notifications WHERE user_id=? AND kind=? AND title=?", (user_id, kind, title)
        ).fetchone():
            return
        created = (datetime.combine(today, time(9, 0)) - timedelta(days=days_ago)).strftime("%Y-%m-%d %H:%M:%S")
        conn.execute(
            """INSERT INTO notifications
               (user_id, actor_id, workspace_id, session_id, kind, title, body, read_at, created_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
            (user_id, actor_id, coaching, session_id, kind, title, body,
             created if read else None, created),
        )

    add(client_id, "assignment", "New workout assigned: Strength Foundations",
        "Your 4-week program starts next week — check Training Plan.", trainer_id, read=True, days_ago=2)
    add(client_id, "booking_confirmed", "Session confirmed",
        "Test Trainer confirmed your session for next Monday at 8:00 AM.", trainer_id, read=False)
    add(client_id, "booking_request", "Booking request received",
        "Your session request for next Wednesday at 8:00 AM is waiting for approval.", trainer_id, read=False)
    add(client_id, "intake_assigned", "New form: Liability Waiver & Consent",
        "Please complete this form for your coach.", trainer_id, read=False)
    add(client_id, "session_comment", "New coach feedback on your session",
        "Test Trainer: Great session — bar speed looked strong.", trainer_id, session_id=today_sid, read=False)
    add(client_id, "goal_milestone", 'You reached 50% on "Bench Press 225 lb (e1RM)"',
        "Current 205 lb / target 225 lb", None, read=True, days_ago=5)

    add(trainer_id, "intake_submitted", "Test Client submitted PAR-Q+ Health Screening",
        "Review the submitted form in Intake.", client_id, read=False)
    add(trainer_id, "booking_request", "New booking request",
        "Test Client requested next Wednesday at 8:00 AM.", client_id, read=False)
    add(trainer_id, "session_comment", "New reply from Test Client",
        "Test Client: Thanks coach — felt much smoother this week!", client_id, read=True, days_ago=3)
    add(trainer_id, "goal_milestone", 'Test Client reached 50% on "Bench Press 225 lb (e1RM)"',
        "Current 205 lb / target 225 lb", None, read=False, days_ago=5)
    add(trainer_id, "booking_confirmed", "Session confirmed with Test Client",
        "Next Monday at 8:00 AM.", client_id, read=True, days_ago=1)


# ---------------------------------------------------------------------------
# Additional demo clients with rich, varied data
# ---------------------------------------------------------------------------

EXTRA_CLIENTS = [
    {
        "name": "Alice Nguyen", "email": "alice@test.local", "phone": "+1 555-0110",
        "theme": "rose", "status": "active", "calendar_shared": 1, "slug": "alice",
        "dob": "1990-07-12", "address": "88 Pacific Ave, Vancouver, BC",
        "ec_name": "Minh Nguyen", "ec_phone": "+1 555-0111",
        "goals_text": "Get stronger with barbell lifts and drop body fat; squat 250 lb and hit 5 pull-ups.",
        "tags": "strength, fat-loss, 4x/week, consistent",
        "plan": "1:1 Online Coaching", "sub_status": "active",
    },
    {
        "name": "Bob Martinez", "email": "bob@test.local", "phone": "+1 555-0120",
        "theme": "warm", "status": "active", "calendar_shared": 0, "slug": "bob",
        "dob": "1986-02-03", "address": "412 Burrard St, Vancouver, BC",
        "ec_name": "Sarah Martinez", "ec_phone": "+1 555-0121",
        "goals_text": "Lose 15 lb, build consistency, and deadlift 315 lb. Travel makes workouts inconsistent.",
        "tags": "fat-loss, busy schedule, at-risk",
        "plan": "1:1 Starter", "sub_status": "active",
    },
    {
        "name": "Priya Shah", "email": "priya@test.local", "phone": "+1 555-0130",
        "theme": "everforest", "status": "active", "calendar_shared": 1, "slug": "priya",
        "dob": "1994-11-21", "address": "77 Davie St, Vancouver, BC",
        "ec_name": "Dev Shah", "ec_phone": "+1 555-0131",
        "goals_text": "Recomp: body fat down to 25%, stronger bench press, and improve lean mass on DEXA.",
        "tags": "recomp, body-fat, paused, lapsed",
        "plan": "Hybrid Strength Coaching", "sub_status": "paused",
    },
    {
        "name": "Marcus Lee", "email": "marcus@test.local", "phone": "+1 555-0140",
        "theme": "tokyo", "status": "active", "calendar_shared": 1, "slug": "marcus",
        "dob": "1998-09-09", "address": "210 Robson St, Vancouver, BC",
        "ec_name": "Grace Lee", "ec_phone": "+1 555-0141",
        "goals_text": "New to lifting: learn technique, hit first 5 pull-ups, and bench 155 lb.",
        "tags": "beginner, onboarding, pull-ups",
        "plan": "1:1 Starter", "sub_status": "active",
    },
    {
        "name": "Eva Kim", "email": "eva@test.local", "phone": "+1 555-0150",
        "theme": "catppuccin", "status": "pending", "calendar_shared": 0, "slug": "eva",
        "dob": "1991-05-27", "address": "", "ec_name": "", "ec_phone": "",
        "goals_text": "", "tags": "", "plan": None, "sub_status": None,
    },
    {
        "name": "Zoe Turner", "email": "zoe@test.local", "phone": "+1 555-0160",
        "theme": "dark", "status": "ended", "calendar_shared": 1, "slug": "zoe",
        "dob": "1988-12-01", "address": "900 Homer St, Vancouver, BC",
        "ec_name": "Alex Turner", "ec_phone": "+1 555-0161",
        "goals_text": "Completed a 12-week cut and strength block; ended coaching after relocating.",
        "tags": "former client, completed, strength",
        "plan": "1:1 Online Coaching", "sub_status": "canceled",
    },
]


def ensure_client_account(conn, trainer_id, coaching, spec):
    uid = ensure_user(
        conn, spec["name"], spec["email"], spec["phone"], "client",
        CLIENT_PASSWORD_HASH, 0, TRAINER_TZ, "USD", spec["theme"],
    )
    personal = ensure_workspace(conn, uid, f"{spec['name']}'s Log", "personal")
    ensure_member(conn, personal, uid, "owner", "active")
    ensure_member(
        conn, coaching, uid, "client", spec["status"], spec["calendar_shared"],
        trainer_id if spec["status"] != "active" else None,
    )
    row = conn.execute(
        "SELECT id FROM trainer_clients WHERE trainer_id=? AND client_id=?", (trainer_id, uid)
    ).fetchone()
    if row:
        conn.execute(
            "UPDATE trainer_clients SET status=?, calendar_shared=? WHERE id=?",
            (spec["status"], spec["calendar_shared"], row[0]),
        )
    else:
        conn.execute(
            "INSERT INTO trainer_clients (trainer_id, client_id, status, calendar_shared) VALUES (?, ?, ?, ?)",
            (trainer_id, uid, spec["status"], spec["calendar_shared"]),
        )
    conn.execute(
        """INSERT INTO client_profiles
           (user_id, date_of_birth, address, emergency_contact_name, emergency_contact_phone, goals, tags, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, datetime('now'))
           ON CONFLICT(user_id) DO UPDATE SET
             date_of_birth=excluded.date_of_birth, address=excluded.address,
             emergency_contact_name=excluded.emergency_contact_name,
             emergency_contact_phone=excluded.emergency_contact_phone,
             goals=excluded.goals, tags=excluded.tags, updated_at=datetime('now')""",
        (uid, spec["dob"], spec["address"], spec["ec_name"], spec["ec_phone"], spec["goals_text"], spec["tags"]),
    )
    return uid, personal


def ensure_subscription(conn, trainer_id, client_id, plan_id, today, *,
                        sessions_per_week, base_price_cents, final_price_cents,
                        discount_percent=0.0, discount_cents=0, status="active",
                        started_days_ago=60):
    row = conn.execute(
        "SELECT id FROM subscriptions WHERE trainer_id=? AND client_id=? AND plan_id=? ORDER BY id LIMIT 1",
        (trainer_id, client_id, plan_id),
    ).fetchone()
    month_start = today.replace(day=1)
    next_month = (month_start + timedelta(days=32)).replace(day=1)
    started = (today - timedelta(days=started_days_ago)).isoformat()
    ends = (today - timedelta(days=14)).isoformat() if status == "canceled" else None
    next_invoice = next_month.isoformat() if status == "active" else None
    current_period_end = next_month.isoformat() if status != "canceled" else ends
    if row:
        return row[0]
    cur = conn.execute(
        """INSERT INTO subscriptions
           (plan_id, trainer_id, client_id, sessions_per_week, base_price_cents,
            discount_percent, discount_cents, final_price_cents, billing_interval, status,
            started_at, ends_at, current_period_end, billing_method, currency,
            billing_period_start, billing_period_end, next_invoice_date)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'monthly', ?, ?, ?, ?, 'offline', 'cad', ?, ?, ?)""",
        (
            plan_id, trainer_id, client_id, sessions_per_week, base_price_cents,
            discount_percent, discount_cents, final_price_cents, status, started, ends,
            current_period_end, month_start.isoformat(), next_month.isoformat(), next_invoice,
        ),
    )
    return cur.lastrowid


def ensure_client_invoice(conn, trainer_id, client_id, subscription_id, today, *,
                          ref, status, kind, subtotal_cents, tax_rate=5.0, paid_cents=0,
                          created_days_ago=20, due_offset_days=7, paid_days_ago=None,
                          description, notes=None, lines):
    row = conn.execute("SELECT id FROM billing_invoices WHERE stripe_invoice_id=?", (ref,)).fetchone()
    if row:
        return row[0]
    settings = conn.execute(
        "SELECT business_name, business_email, business_phone, business_address, tax_label, tax_number FROM trainer_tax_settings WHERE trainer_id=?",
        (trainer_id,),
    ).fetchone()
    seller = settings or ("Test Trainer Strength Co.", "", "", "", "GST", "")
    tax_cents = round(subtotal_cents * tax_rate / 100.0)
    amount_cents = subtotal_cents + tax_cents
    if status == "paid":
        paid_cents = amount_cents
    if paid_days_ago is None and status == "paid":
        paid_days_ago = max(0, created_days_ago - 5)
    paid_at = (
        (today - timedelta(days=paid_days_ago)).strftime("%Y-%m-%d %H:%M:%S")
        if paid_days_ago is not None else None
    )
    created_at = (today - timedelta(days=created_days_ago)).strftime("%Y-%m-%d %H:%M:%S")
    due_date = (today + timedelta(days=due_offset_days)).isoformat()
    cur = conn.execute(
        """INSERT INTO billing_invoices
           (trainer_id, client_id, subscription_id, stripe_invoice_id, amount_cents, currency,
            status, paid_at, created_at, kind, due_date, notes, description, amount_paid_cents,
            subtotal_cents, discount_cents, tax_rate_percent, tax_label, tax_number,
            tax_inclusive, tax_cents, seller_name, seller_email, seller_phone, seller_address)
           VALUES (?, ?, ?, ?, ?, 'cad', ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, 0, ?, ?, ?, ?, ?)""",
        (
            trainer_id, client_id, subscription_id, ref, amount_cents, status,
            paid_at, created_at, kind, due_date, notes, description, paid_cents,
            subtotal_cents, tax_rate, seller[4], seller[5], tax_cents,
            seller[0], seller[1], seller[2], seller[3],
        ),
    )
    inv_id = cur.lastrowid
    conn.execute("UPDATE billing_invoices SET invoice_number=? WHERE id=?", (f"INV-{inv_id:04}", inv_id))
    for desc, qty, unit, amount, lkind in lines:
        conn.execute(
            """INSERT INTO invoice_line_items (invoice_id, description, quantity, unit_amount_cents, amount_cents, kind)
               VALUES (?, ?, ?, ?, ?, ?)""",
            (inv_id, desc, qty, unit, amount, lkind),
        )
    if paid_cents > 0:
        ensure_client_payment(
            conn, trainer_id, client_id, subscription_id, inv_id, paid_cents,
            "etransfer" if paid_cents >= amount_cents else "cash",
            f"seed payment {ref}", today, paid_days_ago or 0,
        )
    return inv_id


def ensure_client_payment(conn, trainer_id, client_id, subscription_id, invoice_id,
                          amount_cents, method, note, today, days_ago):
    if conn.execute(
        "SELECT 1 FROM billing_payments WHERE trainer_id=? AND client_id=? AND note=?",
        (trainer_id, client_id, note),
    ).fetchone():
        return
    paid_at = (today - timedelta(days=days_ago)).strftime("%Y-%m-%d %H:%M:%S")
    conn.execute(
        """INSERT INTO billing_payments
           (trainer_id, client_id, subscription_id, invoice_id, amount_cents, currency, method, note, paid_at)
           VALUES (?, ?, ?, ?, ?, 'cad', ?, ?, ?)""",
        (trainer_id, client_id, subscription_id, invoice_id, amount_cents, method, note, paid_at),
    )


def seed_client_body(conn, client_id, trainer_id, today, *, slug, start_weight, end_weight,
                     start_bf, end_bf, entries, dexa_scans, photos):
    if entries > 1:
        for i in range(entries):
            frac = i / (entries - 1)
            days_ago = int(round(84 * (1 - frac)))
            recorded = (today - timedelta(days=days_ago)).isoformat()
            weight = round(start_weight + (end_weight - start_weight) * frac, 1)
            bf = round(start_bf + (end_bf - start_bf) * frac, 1)
            if not conn.execute(
                "SELECT 1 FROM body_metrics WHERE user_id=? AND recorded_on=?", (client_id, recorded)
            ).fetchone():
                conn.execute(
                    """INSERT INTO body_metrics (user_id, recorded_on, weight, weight_unit, body_fat, notes, created_by)
                       VALUES (?, ?, ?, 'lb', ?, ?, ?)""",
                    (client_id, recorded, weight, bf,
                     "Weekly check-in" if i % 3 == 0 else None,
                     client_id if i % 2 == 0 else trainer_id),
                )
    for scan in dexa_scans:
        scan_date = (today - timedelta(days=scan["days_ago"])).isoformat()
        if not conn.execute(
            "SELECT 1 FROM dexa_scans WHERE user_id=? AND scan_date=?", (client_id, scan_date)
        ).fetchone():
            conn.execute(
                """INSERT INTO dexa_scans
                   (user_id, scan_date, weight, body_fat_pct, lean_mass, fat_mass, bmc, visceral_fat,
                    visceral_fat_unit, bone_density, t_score, z_score, mass_unit, source, raw_filename, notes)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'lb', ?, ?, ?, 'lb', 'DEXA CSV', ?, ?)""",
                (client_id, scan_date, scan["weight"], scan["bf"], scan["lean"], scan["fat"],
                 scan["bmc"], scan["vat"], scan["bmd"], scan["t"], scan["z"],
                 f"dexa-{slug}-{scan_date}.csv", scan["notes"]),
            )
    photo_dir = Path(os.environ.get("GYM_NOTE_PHOTO_DIR", str(ROOT / "uploads" / "photos")))
    photo_dir.mkdir(parents=True, exist_ok=True)
    for idx, (days_ago, notes) in enumerate(photos, start=1):
        filename = f"seed-{slug}-{idx}.png"
        path = photo_dir / filename
        if not path.exists():
            path.write_bytes(make_png(24, 24, (60 + idx * 40 % 150, 80 + len(slug) * 15, 140)))
        stored_path = os.path.join(os.environ.get("GYM_NOTE_PHOTO_DIR", "uploads/photos").rstrip("/"), filename)
        if not conn.execute(
            "SELECT 1 FROM progress_photos WHERE user_id=? AND file_path=?", (client_id, stored_path)
        ).fetchone():
            conn.execute(
                """INSERT INTO progress_photos (user_id, taken_on, file_path, content_type, notes, uploaded_by)
                   VALUES (?, ?, ?, 'image/png', ?, ?)""",
                (client_id, (today - timedelta(days=days_ago)).isoformat(), stored_path, notes, client_id),
            )


def seed_program_history_for_client(conn, coaching, trainer_id, client_id, sub_id, prog_id, days,
                                    prog_name, start_monday, today, *, complete_fn, reviewed_fn,
                                    shared_fn, grade_fn, progression_offset=0, recent_sub_days=10):
    for day_id, week_num, dow, tid, dnotes in days:
        sched = start_monday + timedelta(days=(week_num - 1) * 7 + dow)
        if sched > today:
            continue
        notes = f"{prog_name} · Week {week_num}" + (f" · {dnotes}" if dnotes else "")
        aid, _ = ensure_assignment(conn, trainer_id, client_id, coaching, tid, sched.isoformat(), notes, prog_id, day_id)
        if not complete_fn(week_num, dow, sched):
            continue
        tpl_name = conn.execute("SELECT name FROM workout_templates WHERE id=?", (tid,)).fetchone()[0]
        progression_week = progression_offset + max(0, (sched - start_monday).days // 7)
        reviewed = reviewed_fn(week_num, dow, sched)
        grade = grade_fn(week_num, dow) if reviewed else None
        sub_link = sub_id if (today - sched).days <= recent_sub_days else None
        sid = create_session_from_template(
            conn, trainer_id, client_id, tid, sched, f"{tpl_name} — Week {week_num}",
            progression_week, reviewed=reviewed, feedback_shared=shared_fn(week_num, dow),
            grade=grade, created_by=client_id, subscription_id=sub_link,
            coaching_week_label=f"Week {week_num}",
        )
        conn.execute(
            "UPDATE workout_assignments SET completed_session_id=?, completed_at=? WHERE id=?",
            (sid, (sched + timedelta(hours=18)).strftime("%Y-%m-%d %H:%M:%S"), aid),
        )


def seed_upcoming_program_for_client(conn, coaching, trainer_id, client_id, prog_id, days,
                                     prog_name, next_monday):
    created = 0
    for day_id, week_num, dow, tid, dnotes in days:
        sched = next_monday + timedelta(days=(week_num - 1) * 7 + dow)
        notes = f"{prog_name} · Week {week_num}" + (f" · {dnotes}" if dnotes else "")
        _, was_created = ensure_assignment(
            conn, trainer_id, client_id, coaching, tid, sched.isoformat(), notes, prog_id, day_id
        )
        if was_created:
            created += 1
    return created


def seed_client_comments(conn, trainer_id, client_id, today):
    rows = conn.execute(
        """SELECT id, title, session_date, reviewed_at, feedback_shared
           FROM sessions WHERE user_id=? AND archived_at IS NULL ORDER BY session_date, id""",
        (client_id,),
    ).fetchall()
    shared_reviewed = [r for r in rows if r[3] and r[4]]
    for idx, (sid, _title, session_date, _rev, _shared) in enumerate(shared_reviewed):
        if idx % 4 != 0:
            continue
        body = (
            "Nice work — keep the same load next week and focus on crisp reps."
            if idx % 8 == 0 else
            "Strong session. Try adding a small load increase on the first working set."
        )
        if not conn.execute(
            "SELECT 1 FROM session_comments WHERE session_id=? AND author_id=? AND body=?",
            (sid, trainer_id, body),
        ).fetchone():
            conn.execute(
                "INSERT INTO session_comments (session_id, author_id, body, created_at) VALUES (?, ?, ?, ?)",
                (sid, trainer_id, body, f"{session_date} 10:30:00"),
            )
        if idx == 0 and not conn.execute(
            "SELECT 1 FROM session_comments WHERE session_id=? AND author_id=?", (sid, client_id)
        ).fetchone():
            conn.execute(
                "INSERT INTO session_comments (session_id, author_id, body, created_at) VALUES (?, ?, ?, ?)",
                (sid, client_id, "Thanks — appreciate the feedback!", f"{session_date} 12:15:00"),
            )
    if shared_reviewed:
        sid = shared_reviewed[0][0]
        b = conn.execute(
            "SELECT id FROM blocks WHERE session_id=? ORDER BY sort_order LIMIT 1", (sid,)
        ).fetchone()
        if b and not conn.execute(
            "SELECT 1 FROM session_item_comments WHERE session_id=? AND block_id=? AND author_id=?",
            (sid, b[0], trainer_id),
        ).fetchone():
            conn.execute(
                "INSERT INTO session_item_comments (session_id, block_id, author_id, body) VALUES (?, ?, ?, ?)",
                (sid, b[0], trainer_id, "Great tempo here — keep it controlled."),
            )
    recent = conn.execute(
        "SELECT id FROM sessions WHERE user_id=? AND archived_at IS NULL ORDER BY session_date DESC LIMIT 3",
        (client_id,),
    ).fetchall()
    for idx, (sid,) in enumerate(recent):
        if not conn.execute("SELECT 1 FROM session_checkin_extras WHERE session_id=?", (sid,)).fetchone():
            conn.execute(
                """INSERT INTO session_checkin_extras (session_id, fatigue, work_stress, pain_severity, pain_location)
                   VALUES (?, ?, ?, ?, ?)""",
                (sid, 2 + idx % 3, 1 + idx % 3, 1, None),
            )


def seed_intake_for_client(conn, form_ids, coaching, trainer_id, client_id, name, today, statuses):
    def answer_for(qt, options, label):
        label_l = label.lower()
        if qt == "yes_no":
            return "No"
        if qt == "checkbox":
            return "Yes"
        if qt in ("single_choice", "multi_choice"):
            return (options.splitlines()[0] if options else "")
        if qt == "date":
            return "1990-01-01"
        if qt == "signature":
            return name
        if qt == "number":
            return "3"
        if "emergency" in label_l or "phone" in label_l:
            return "Emergency contact +1 555-0100"
        if "name" in label_l:
            return name
        if "goal" in label_l:
            return "Build strength, move consistently, and feel better."
        if "injur" in label_l or "medical" in label_l:
            return "None."
        return "No additional notes."

    for form_name, (status, due_offset, submitted_days_ago, reviewed_days_ago) in statuses.items():
        fid = form_ids[form_name]
        row = conn.execute(
            "SELECT id FROM intake_assignments WHERE form_id=? AND client_id=?", (fid, client_id)
        ).fetchone()
        if row:
            aid = row[0]
        else:
            cur = conn.execute(
                """INSERT INTO intake_assignments
                   (form_id, trainer_id, client_id, workspace_id, status, due_date, assigned_at,
                    submitted_at, reviewed_at, reviewed_by, coach_note)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
                (
                    fid, trainer_id, client_id, coaching, status,
                    (today + timedelta(days=due_offset)).isoformat(),
                    (today - timedelta(days=15)).strftime("%Y-%m-%d %H:%M:%S"),
                    (today - timedelta(days=submitted_days_ago)).strftime("%Y-%m-%d %H:%M:%S") if submitted_days_ago is not None else None,
                    (today - timedelta(days=reviewed_days_ago)).strftime("%Y-%m-%d %H:%M:%S") if reviewed_days_ago is not None else None,
                    trainer_id if reviewed_days_ago is not None else None,
                    "Looks good — cleared to train." if reviewed_days_ago is not None else "",
                ),
            )
            aid = cur.lastrowid
        if status in ("submitted", "reviewed"):
            qrows = conn.execute(
                "SELECT id, label, question_type, options FROM intake_form_questions WHERE form_id=? ORDER BY sort_order, id",
                (fid,),
            ).fetchall()
            for qid, label, qt, options in qrows:
                if not conn.execute(
                    "SELECT 1 FROM intake_answers WHERE assignment_id=? AND question_id=?", (aid, qid)
                ).fetchone():
                    conn.execute(
                        "INSERT INTO intake_answers (assignment_id, question_id, answer) VALUES (?, ?, ?)",
                        (aid, qid, answer_for(qt, options, label)),
                    )


def add_client_notification(conn, user_id, actor_id, coaching, kind, title, body, *, read=False,
                            days_ago=0, session_id=None, today):
    if conn.execute(
        "SELECT 1 FROM notifications WHERE user_id=? AND kind=? AND title=?", (user_id, kind, title)
    ).fetchone():
        return
    ts = (datetime.combine(today, time(9, 0)) - timedelta(days=days_ago)).strftime("%Y-%m-%d %H:%M:%S")
    conn.execute(
        """INSERT INTO notifications
           (user_id, actor_id, workspace_id, session_id, kind, title, body, read_at, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)""",
        (user_id, actor_id, coaching, session_id, kind, title, body, ts if read else None, ts),
    )


def seed_extra_clients(conn, trainer_id, coaching, client_id, sub_id, template_ids,
                       program_rows, form_ids, today, photo_dir):
    prog_by_name = {name: (pid, days) for pid, name, days in program_rows}
    plan_rows = {
        r[1]: r[0] for r in conn.execute(
            "SELECT id, name FROM trainer_plans WHERE trainer_id=?", (trainer_id,)
        ).fetchall()
    }
    start_today_week = monday_of(today)
    next_monday = start_today_week + timedelta(days=7)

    ids = {}
    subs = {}
    for spec in EXTRA_CLIENTS:
        uid, personal = ensure_client_account(conn, trainer_id, coaching, spec)
        ids[spec["slug"]] = uid
        if spec["status"] == "pending":
            add_client_notification(
                conn, uid, trainer_id, coaching, "invite", "Coaching invite",
                f"{'Test Trainer'} invited you to join Test Trainer's Coaching",
                days_ago=3, today=today,
            )
            add_client_notification(
                conn, trainer_id, uid, coaching, "invite_response", f"{spec['name']} invite pending",
                "Waiting for client to accept the coaching invite.", days_ago=3, today=today,
            )
            continue

        if spec["plan"]:
            plan_id = plan_rows[spec["plan"]]
            if spec["slug"] == "alice":
                sub = ensure_subscription(
                    conn, trainer_id, uid, plan_id, today, sessions_per_week=2,
                    base_price_cents=24000, final_price_cents=24000, started_days_ago=75,
                )
            elif spec["slug"] == "bob":
                sub = ensure_subscription(
                    conn, trainer_id, uid, plan_id, today, sessions_per_week=1,
                    base_price_cents=15000, discount_percent=10.0, discount_cents=1500,
                    final_price_cents=13500, started_days_ago=55,
                )
            elif spec["slug"] == "priya":
                sub = ensure_subscription(
                    conn, trainer_id, uid, plan_id, today, sessions_per_week=3,
                    base_price_cents=32000, discount_percent=5.0, discount_cents=1600,
                    final_price_cents=30400, status="paused", started_days_ago=90,
                )
            elif spec["slug"] == "marcus":
                sub = ensure_subscription(
                    conn, trainer_id, uid, plan_id, today, sessions_per_week=1,
                    base_price_cents=15000, final_price_cents=15000, started_days_ago=25,
                )
            elif spec["slug"] == "zoe":
                sub = ensure_subscription(
                    conn, trainer_id, uid, plan_id, today, sessions_per_week=2,
                    base_price_cents=24000, final_price_cents=24000,
                    status="canceled", started_days_ago=150,
                )
            else:
                sub = None
            subs[spec["slug"]] = sub
        else:
            sub = None

    # --- Alice: consistent, on-track, rich history & progress ---
    alice = ids["alice"]
    alice_sub = subs["alice"]
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, alice, trainer_id, "Consistent 4x/week. Squat depth improved; ready for heavier top sets.", (today - timedelta(days=10)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, alice, trainer_id, "DEXA check-in: lean mass up, fat mass down. Keep protein around 140 g/day.", (today - timedelta(days=4)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    ensure_goal(conn, coaching, alice, trainer_id, today, title="Back Squat 250 lb", category="strength",
                metric_type="exercise_max_weight", exercise_name="Back Squat", start_value=175.0,
                target_value=250.0, unit="lb", start_days_ago=65, target_days_ahead=20)
    ensure_goal(conn, coaching, alice, trainer_id, today, title="Incline Dumbbell Press 80 lb (e1RM)", category="strength",
                metric_type="exercise_e1rm", exercise_name="Incline Dumbbell Press", start_value=50.0,
                target_value=80.0, unit="lb", start_days_ago=65, target_days_ahead=30)
    ensure_goal(conn, coaching, alice, trainer_id, today, title="Body fat 22%", category="body",
                metric_type="body_fat", start_value=27.0, target_value=22.0, unit="%",
                start_days_ago=70, target_days_ahead=40)
    ensure_goal(conn, coaching, alice, trainer_id, today, title="Deadlift 225 lb", category="strength",
                metric_type="exercise_max_weight", exercise_name="Deadlift", start_value=155.0,
                target_value=225.0, unit="lb", start_days_ago=120, target_days_ahead=-45,
                status="completed", completed_days_ago=40, achieved_value=227.5)
    seed_client_body(
        conn, alice, trainer_id, today, slug="alice", start_weight=152.0, end_weight=145.5,
        start_bf=27.0, end_bf=24.2, entries=11,
        dexa_scans=[
            {"days_ago": 80, "weight": 152.0, "bf": 27.1, "lean": 105.5, "fat": 39.2, "bmc": 6.8,
             "vat": 1.4, "bmd": 1.18, "t": 0.2, "z": 0.4, "notes": "Baseline scan"},
            {"days_ago": 12, "weight": 146.2, "bf": 24.4, "lean": 108.0, "fat": 34.9, "bmc": 6.9,
             "vat": 1.1, "bmd": 1.20, "t": 0.3, "z": 0.5, "notes": "Lean mass up, fat down"},
        ],
        photos=[(55, "Baseline check-in"), (5, "6-week progress photo")],
    )
    ppl_pid, ppl_days = prog_by_name["4-Week Push Pull Legs Hypertrophy"]
    seed_program_history_for_client(
        conn, coaching, trainer_id, alice, alice_sub, ppl_pid, ppl_days,
        "4-Week Push Pull Legs Hypertrophy", start_today_week - timedelta(weeks=6), today,
        complete_fn=lambda w, d, s: not (w == 4 and d == 5),
        reviewed_fn=lambda w, d, s: (today - s).days > 2,
        shared_fn=lambda w, d: (w + d) % 5 != 0,
        grade_fn=lambda w, d: ["excellent", "good", "good", "excellent"][(w + d) % 4],
        progression_offset=0,
    )
    for idx, (days_ago, tpl_name, grade, reviewed) in enumerate([
        (23, "Mobility & Recovery", "good", True),
        (9, "Conditioning & Core", "excellent", True),
        (1, "Push Hypertrophy", None, False),
    ]):
        sched = today - timedelta(days=days_ago)
        create_session_from_template(
            conn, trainer_id, alice, template_ids[tpl_name], sched, tpl_name,
            progression_week=7, reviewed=reviewed, feedback_shared=reviewed,
            grade=grade, created_by=alice, subscription_id=alice_sub if days_ago <= 7 else None,
        )
    seed_upcoming_program_for_client(
        conn, coaching, trainer_id, alice, prog_by_name["4-Week Strength Foundation"][0],
        prog_by_name["4-Week Strength Foundation"][1], "4-Week Strength Foundation", next_monday,
    )
    seed_client_comments(conn, trainer_id, alice, today)
    seed_intake_for_client(conn, form_ids, coaching, trainer_id, alice, "Alice Nguyen", today, {
        "New Client Intake": ("reviewed", -10, 16, 14),
        "PAR-Q+ Health Screening": ("reviewed", -10, 16, 13),
        "Liability Waiver & Consent": ("submitted", 0, 2, None),
    })
    ensure_client_invoice(
        conn, trainer_id, alice, alice_sub, today, ref="seed-alice-paid-1", status="paid",
        kind="subscription", subtotal_cents=24000, paid_cents=25200, created_days_ago=32,
        due_offset_days=-22, paid_days_ago=26, description="Monthly coaching — previous cycle",
        lines=[("Monthly coaching — 2x/week", 1, 24000, 24000, "subscription")],
    )
    ensure_client_invoice(
        conn, trainer_id, alice, alice_sub, today, ref="seed-alice-open-2", status="partial",
        kind="manual", subtotal_cents=30000, paid_cents=6000, created_days_ago=4,
        due_offset_days=6, description="Monthly coaching + extra session pack", notes="Auto-pay pending",
        lines=[("Monthly coaching — 2x/week", 1, 24000, 24000, "subscription"),
               ("Extra 1:1 session", 1, 6000, 6000, "ad_hoc")],
    )

    # --- Bob: at-risk, missed assignments, overdue goal + overdue invoice ---
    bob = ids["bob"]
    bob_sub = subs["bob"]
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, bob, trainer_id, "Travel schedule derailing training. Try 2 short sessions on travel weeks and pick one habit to keep.", (today - timedelta(days=6)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, bob, trainer_id, "Check in on motivation and sleep; missed the last 3 scheduled workouts.", (today - timedelta(days=2)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    ensure_goal(conn, coaching, bob, trainer_id, today, title="Lose 15 lb (target under 197 lb)", category="body",
                metric_type="body_weight", start_value=212.0, target_value=197.0, unit="lb",
                start_days_ago=90, target_days_ahead=-5, status="active",
                notes="Target date passed — coach review needed.")
    ensure_goal(conn, coaching, bob, trainer_id, today, title="Deadlift 405 lb", category="strength",
                metric_type="exercise_max_weight", exercise_name="Deadlift", start_value=225.0,
                target_value=405.0, unit="lb", start_days_ago=55, target_days_ahead=5)
    ensure_goal(conn, coaching, bob, trainer_id, today, title="Body fat 20%", category="body",
                metric_type="body_fat", start_value=28.0, target_value=20.0, unit="%",
                start_days_ago=70, target_days_ahead=45)
    seed_client_body(
        conn, bob, trainer_id, today, slug="bob", start_weight=212.0, end_weight=208.4,
        start_bf=28.0, end_bf=26.5, entries=9,
        dexa_scans=[{"days_ago": 70, "weight": 212.0, "bf": 28.2, "lean": 143.5, "fat": 60.1, "bmc": 7.4,
                     "vat": 1.9, "bmd": 1.16, "t": -0.1, "z": 0.2, "notes": "Baseline scan"}],
        photos=[(45, "Start of cut"), (4, "Recent check-in")],
    )
    strength_pid, strength_days = prog_by_name["4-Week Strength Foundation"]
    seed_program_history_for_client(
        conn, coaching, trainer_id, bob, bob_sub, strength_pid, strength_days,
        "4-Week Strength Foundation", start_today_week - timedelta(weeks=4), today,
        complete_fn=lambda w, d, s: (w <= 2) or (w == 3 and d in (0, 2)) or (w == 4 and d == 0),
        reviewed_fn=lambda w, d, s: (today - s).days > 7,
        shared_fn=lambda w, d: (w + d) % 4 != 0,
        grade_fn=lambda w, d: ["good", "needs_improvement", "good", "excellent"][(w + d) % 4],
        progression_offset=1,
    )
    seed_upcoming_program_for_client(
        conn, coaching, trainer_id, bob, prog_by_name["2-Week Beginner Kickstart"][0],
        prog_by_name["2-Week Beginner Kickstart"][1], "2-Week Beginner Kickstart", next_monday,
    )
    seed_client_comments(conn, trainer_id, bob, today)
    seed_intake_for_client(conn, form_ids, coaching, trainer_id, bob, "Bob Martinez", today, {
        "New Client Intake": ("submitted", 0, 1, None),
        "PAR-Q+ Health Screening": ("pending", 4, None, None),
        "Liability Waiver & Consent": ("reviewed", -8, 12, 10),
    })
    ensure_client_invoice(
        conn, trainer_id, bob, bob_sub, today, ref="seed-bob-paid-1", status="paid",
        kind="subscription", subtotal_cents=13500, created_days_ago=34, due_offset_days=-24,
        paid_days_ago=27, description="Monthly coaching — previous cycle",
        lines=[("Monthly coaching — 1x/week", 1, 13500, 13500, "subscription")],
    )
    ensure_client_invoice(
        conn, trainer_id, bob, bob_sub, today, ref="seed-bob-overdue-2", status="overdue",
        kind="subscription", subtotal_cents=13500, created_days_ago=18, due_offset_days=-8,
        description="Monthly coaching — current cycle", notes="Payment reminder sent twice",
        lines=[("Monthly coaching — 1x/week", 1, 13500, 13500, "subscription")],
    )

    # --- Priya: lapsed/inactive > 20 days, paused subscription, overdue goal ---
    priya = ids["priya"]
    priya_sub = subs["priya"]
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, priya, trainer_id, "Inactive for 3 weeks — reached out twice, no reply. Subscription paused.", (today - timedelta(days=12)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, priya, trainer_id, "Loves strength work; try sending a short 20-minute comeback session.", (today - timedelta(days=5)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    ensure_goal(conn, coaching, priya, trainer_id, today, title="Body fat 25%", category="body",
                metric_type="body_fat", start_value=31.0, target_value=25.0, unit="%",
                start_days_ago=95, target_days_ahead=-10, status="active",
                notes="Overdue — client went quiet.")
    ensure_goal(conn, coaching, priya, trainer_id, today, title="Bench Press 95 lb (e1RM)", category="strength",
                metric_type="exercise_e1rm", exercise_name="Bench Press", start_value=80.0,
                target_value=95.0, unit="lb", start_days_ago=70, target_days_ahead=25)
    ensure_goal(conn, coaching, priya, trainer_id, today, title="DEXA lean mass 118 lb", category="body",
                metric_type="dexa_lean_mass", start_value=108.5, target_value=118.0, unit="lb",
                start_days_ago=90, target_days_ahead=20)
    ensure_goal(conn, coaching, priya, trainer_id, today, title="Drink 2L water daily", category="habit",
                metric_type="custom", start_value=None, target_value=None, unit="days",
                start_days_ago=60, target_days_ahead=-20, status="completed",
                completed_days_ago=25, notes="Completed 30-day habit streak.")
    seed_client_body(
        conn, priya, trainer_id, today, slug="priya", start_weight=170.0, end_weight=166.5,
        start_bf=31.0, end_bf=29.3, entries=10,
        dexa_scans=[
            {"days_ago": 95, "weight": 170.0, "bf": 31.2, "lean": 108.5, "fat": 53.0, "bmc": 6.6,
             "vat": 1.7, "bmd": 1.14, "t": 0.0, "z": 0.2, "notes": "Baseline scan"},
            {"days_ago": 20, "weight": 166.8, "bf": 29.4, "lean": 110.2, "fat": 49.1, "bmc": 6.7,
             "vat": 1.6, "bmd": 1.15, "t": 0.1, "z": 0.3, "notes": "Lean mass slowly increasing"},
        ],
        photos=[(60, "Starting point"), (21, "Last check-in before lapse")],
    )
    seed_program_history_for_client(
        conn, coaching, trainer_id, priya, priya_sub, strength_pid, strength_days,
        "4-Week Strength Foundation", start_today_week - timedelta(weeks=5), today,
        complete_fn=lambda w, d, s: (w <= 2) or (w == 3 and d == 0),
        reviewed_fn=lambda w, d, s: True,
        shared_fn=lambda w, d: (w + d) % 3 != 0,
        grade_fn=lambda w, d: ["good", "good", "needs_improvement", "excellent"][(w + d) % 4],
        progression_offset=0,
    )
    seed_client_comments(conn, trainer_id, priya, today)
    seed_intake_for_client(conn, form_ids, coaching, trainer_id, priya, "Priya Shah", today, {
        "New Client Intake": ("reviewed", -12, 18, 15),
        "PAR-Q+ Health Screening": ("submitted", 0, 3, None),
        "Liability Waiver & Consent": ("pending", 3, None, None),
    })
    ensure_client_invoice(
        conn, trainer_id, priya, priya_sub, today, ref="seed-priya-paid-1", status="paid",
        kind="subscription", subtotal_cents=30400, created_days_ago=38, due_offset_days=-28,
        paid_days_ago=30, description="Monthly coaching — previous cycle",
        lines=[("Monthly coaching — 3x/week", 1, 30400, 30400, "subscription")],
    )
    ensure_client_invoice(
        conn, trainer_id, priya, priya_sub, today, ref="seed-priya-overdue-2", status="overdue",
        kind="subscription", subtotal_cents=30400, created_days_ago=20, due_offset_days=-12,
        description="Monthly coaching — paused cycle", notes="Subscription paused; invoice unpaid",
        lines=[("Monthly coaching — 3x/week", 1, 30400, 30400, "subscription")],
    )

    # --- Marcus: new client, onboarding, few sessions, upcoming program ---
    marcus = ids["marcus"]
    marcus_sub = subs["marcus"]
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, marcus, trainer_id, "New client — learning squat/bench/row patterns. Great coachability; needs reminders on tempo and rest.", (today - timedelta(days=7)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    ensure_goal(conn, coaching, marcus, trainer_id, today, title="Lat Pulldown 10 reps", category="strength",
                metric_type="exercise_reps", exercise_name="Lat Pulldown", rep_target=10, start_value=6.0,
                target_value=10.0, unit="reps", start_days_ago=28, target_days_ahead=40)
    ensure_goal(conn, coaching, marcus, trainer_id, today, title="Incline Dumbbell Press 65 lb (e1RM)", category="strength",
                metric_type="exercise_e1rm", exercise_name="Incline Dumbbell Press", start_value=45.0,
                target_value=65.0, unit="lb", start_days_ago=28, target_days_ahead=35)
    ensure_goal(conn, coaching, marcus, trainer_id, today, title="Body weight 168–173 lb", category="body",
                metric_type="body_weight", start_value=178.0, range_low=168.0, range_high=173.0,
                unit="lb", start_days_ago=28, target_days_ahead=30)
    seed_client_body(
        conn, marcus, trainer_id, today, slug="marcus", start_weight=178.0, end_weight=175.2,
        start_bf=22.0, end_bf=21.2, entries=4,
        dexa_scans=[{"days_ago": 25, "weight": 178.0, "bf": 22.1, "lean": 136.5, "fat": 39.3, "bmc": 7.0,
                     "vat": 1.0, "bmd": 1.22, "t": 0.5, "z": 0.7, "notes": "Onboarding baseline scan"}],
        photos=[(20, "Start photo"), (2, "2-week check-in")],
    )
    for days_ago, tpl_name, reviewed, grade in [
        (24, "Push Hypertrophy", True, "good"),
        (22, "Pull Hypertrophy", True, "good"),
        (20, "Leg Hypertrophy", True, "excellent"),
        (13, "Conditioning & Core", True, "good"),
        (10, "Mobility & Recovery", True, "good"),
        (4, "Push Hypertrophy", False, None),
    ]:
        sched = today - timedelta(days=days_ago)
        create_session_from_template(
            conn, trainer_id, marcus, template_ids[tpl_name], sched, tpl_name,
            progression_week=2, reviewed=reviewed, feedback_shared=reviewed,
            grade=grade, created_by=marcus, subscription_id=marcus_sub if days_ago <= 10 else None,
            coaching_week_label=None,
        )
    seed_upcoming_program_for_client(
        conn, coaching, trainer_id, marcus, prog_by_name["4-Week Push Pull Legs Hypertrophy"][0],
        prog_by_name["4-Week Push Pull Legs Hypertrophy"][1], "4-Week Push Pull Legs Hypertrophy",
        next_monday,
    )
    seed_client_comments(conn, trainer_id, marcus, today)
    seed_intake_for_client(conn, form_ids, coaching, trainer_id, marcus, "Marcus Lee", today, {
        "New Client Intake": ("pending", 3, None, None),
        "PAR-Q+ Health Screening": ("pending", 3, None, None),
        "Liability Waiver & Consent": ("submitted", 0, 1, None),
    })
    ensure_client_invoice(
        conn, trainer_id, marcus, marcus_sub, today, ref="seed-marcus-paid-1", status="paid",
        kind="subscription", subtotal_cents=15000, created_days_ago=24, due_offset_days=-14,
        paid_days_ago=18, description="Monthly coaching — first month",
        lines=[("Monthly coaching — 1x/week", 1, 15000, 15000, "subscription")],
    )
    ensure_client_invoice(
        conn, trainer_id, marcus, marcus_sub, today, ref="seed-marcus-open-2", status="unpaid",
        kind="subscription", subtotal_cents=15000, created_days_ago=2, due_offset_days=10,
        description="Monthly coaching — next cycle",
        lines=[("Monthly coaching — 1x/week", 1, 15000, 15000, "subscription")],
    )

    # --- Zoe: ended client with history, completed goals, canceled subscription ---
    zoe = ids["zoe"]
    zoe_sub = subs["zoe"]
    conn.execute(
        "INSERT OR IGNORE INTO trainer_client_notes (workspace_id, client_id, author_id, body, created_at) VALUES (?, ?, ?, ?, ?)",
        (coaching, zoe, trainer_id, "Ended coaching after relocating. Great 12-week block — continued independent program shared.", (today - timedelta(days=20)).strftime("%Y-%m-%d %H:%M:%S")),
    )
    ensure_goal(conn, coaching, zoe, trainer_id, today, title="Body weight under 165 lb", category="body",
                metric_type="body_weight", start_value=175.0, target_value=165.0, unit="lb",
                start_days_ago=140, target_days_ahead=-60, status="completed",
                completed_days_ago=58, achieved_value=163.8)
    ensure_goal(conn, coaching, zoe, trainer_id, today, title="Back Squat 185 lb", category="strength",
                metric_type="exercise_max_weight", exercise_name="Back Squat", start_value=135.0,
                target_value=185.0, unit="lb", start_days_ago=140, target_days_ahead=-55,
                status="completed", completed_days_ago=62, achieved_value=187.5)
    seed_client_body(
        conn, zoe, trainer_id, today, slug="zoe", start_weight=175.0, end_weight=163.5,
        start_bf=30.0, end_bf=25.5, entries=8,
        dexa_scans=[{"days_ago": 130, "weight": 175.0, "bf": 30.1, "lean": 122.3, "fat": 52.7, "bmc": 6.5,
                     "vat": 1.5, "bmd": 1.17, "t": 0.1, "z": 0.3, "notes": "Start of 12-week block"}],
        photos=[(120, "Before block"), (30, "End of block")],
    )
    seed_program_history_for_client(
        conn, coaching, trainer_id, zoe, zoe_sub, strength_pid, strength_days,
        "4-Week Strength Foundation", start_today_week - timedelta(weeks=12), today,
        complete_fn=lambda w, d, s: not (w == 4 and d == 4),
        reviewed_fn=lambda w, d, s: True,
        shared_fn=lambda w, d: True,
        grade_fn=lambda w, d: ["good", "excellent", "good", "excellent"][(w + d) % 4],
        progression_offset=0,
    )
    seed_client_comments(conn, trainer_id, zoe, today)
    seed_intake_for_client(conn, form_ids, coaching, trainer_id, zoe, "Zoe Turner", today, {
        "New Client Intake": ("reviewed", -60, 70, 68),
        "PAR-Q+ Health Screening": ("reviewed", -60, 70, 67),
        "Liability Waiver & Consent": ("reviewed", -60, 70, 67),
    })
    ensure_client_invoice(
        conn, trainer_id, zoe, zoe_sub, today, ref="seed-zoe-paid-1", status="paid",
        kind="subscription", subtotal_cents=24000, created_days_ago=70, due_offset_days=-60,
        paid_days_ago=64, description="Monthly coaching — final month",
        lines=[("Monthly coaching — 2x/week", 1, 24000, 24000, "subscription")],
    )
    ensure_client_invoice(
        conn, trainer_id, zoe, zoe_sub, today, ref="seed-zoe-paid-2", status="paid",
        kind="subscription", subtotal_cents=24000, created_days_ago=40, due_offset_days=-30,
        paid_days_ago=34, description="Monthly coaching — final month",
        lines=[("Monthly coaching — 2x/week", 1, 24000, 24000, "subscription")],
    )

    # Notifications for extra clients + trainer
    for slug, name, session_pick in (("alice", "Alice Nguyen", alice), ("bob", "Bob Martinez", bob),
                                     ("priya", "Priya Shah", priya), ("marcus", "Marcus Lee", marcus),
                                     ("zoe", "Zoe Turner", zoe)):
        uid = ids[slug]
        add_client_notification(conn, uid, trainer_id, coaching, "assignment",
                                "New workout assigned: Strength Foundations",
                                "Check Training Plan for your scheduled sessions.", read=True, days_ago=5, today=today)
        if slug in ("alice", "marcus"):
            add_client_notification(conn, uid, trainer_id, coaching, "booking_confirmed", "Session confirmed",
                                    "Test Trainer confirmed your upcoming session.", days_ago=1, today=today)
            add_client_notification(conn, uid, trainer_id, coaching, "intake_assigned", "New form: PAR-Q+ Health Screening",
                                    "Please complete this form for your coach.", days_ago=2, today=today)
        if slug in ("bob", "priya"):
            add_client_notification(conn, uid, trainer_id, coaching, "session_comment", "New coach feedback on your session",
                                    "Test Trainer left feedback on your last workout.", read=True, days_ago=3, today=today)
        if slug == "bob":
            add_client_notification(conn, uid, trainer_id, coaching, "goal_milestone",
                                    'You reached 50% on "Body fat 20%"', "Current 26.5% / target 20%",
                                    days_ago=6, today=today)
        if slug in ("alice", "bob", "priya", "marcus"):
            add_client_notification(conn, trainer_id, uid, coaching, "session_comment",
                                    f"New reply from {name}", f"{name} replied to your feedback.", days_ago=2, today=today)
        if slug in ("bob", "marcus"):
            add_client_notification(conn, trainer_id, uid, coaching, "intake_submitted",
                                    f"{name} submitted intake forms", "Review the submitted form in Intake.",
                                    days_ago=1, today=today)

    return ids, subs


def seed_extra_scheduling(conn, trainer_id, main_client_id, main_sub_id, ids, subs,
                          scheduling_info, today):
    series_id = scheduling_info["series_id"]
    tuesday = scheduling_info["tuesday"]
    next_monday = scheduling_info["next_monday"]
    next_wednesday = scheduling_info["next_wednesday"]
    next_friday = scheduling_info["next_friday"]

    # Group recurring series participants (Test Client already added)
    for slug in ("alice", "bob", "priya"):
        uid = ids[slug]
        sub = subs.get(slug)
        if not conn.execute(
            "SELECT 1 FROM recurring_series_participants WHERE series_id=? AND client_id=?",
            (series_id, uid),
        ).fetchone():
            conn.execute(
                "INSERT INTO recurring_series_participants (series_id, client_id, subscription_id) VALUES (?, ?, ?)",
                (series_id, uid, sub),
            )
        for week in range(8):
            d = tuesday + timedelta(weeks=week)
            slot_id = ensure_slot(conn, trainer_id, d, "18:00", 60, 4, source="recurring")
            conn.execute(
                "UPDATE trainer_slots SET recurring_series_id=? WHERE id=? AND recurring_series_id IS NULL",
                (series_id, slot_id),
            )
            ensure_booking(conn, slot_id, uid, sub, "confirmed", recurring_series_id=series_id)

    # Today's slots/bookings — makes Today agenda and "left this week" non-empty
    today_17 = ensure_slot(conn, trainer_id, today, "17:00", 60, 2)
    ensure_booking(conn, today_17, main_client_id, main_sub_id, "confirmed")
    ensure_booking(conn, today_17, ids["alice"], subs["alice"], "confirmed")
    today_10 = ensure_slot(conn, trainer_id, today, "10:00", 60, 2)
    ensure_booking(conn, today_10, ids["bob"], subs["bob"], "confirmed")
    today_08 = ensure_slot(conn, trainer_id, today, "08:00", 60, 2)
    ensure_booking(conn, today_08, ids["priya"], subs["priya"], "canceled",
                   cancel_reason="Sick", canceled_by=ids["priya"], late_cancel=False)

    # Tomorrow (within current week) confirmed booking for Alice
    tomorrow = today + timedelta(days=1)
    if tomorrow.weekday() == 6:
        sunday_slot = ensure_slot(conn, trainer_id, tomorrow, "09:00", 60, 2)
        ensure_booking(conn, sunday_slot, ids["alice"], subs["alice"], "confirmed")

    # Next Monday group slot capacity bumped; multiple bookings
    monday_slot = ensure_slot(conn, trainer_id, next_monday, "08:00", 60, 4)
    ensure_booking(conn, monday_slot, ids["alice"], subs["alice"], "confirmed")
    ensure_booking(conn, monday_slot, ids["bob"], subs["bob"], "confirmed")
    ensure_booking(conn, monday_slot, ids["marcus"], subs["marcus"], "pending_approval")

    # Next Wednesday pending + Alice pending, capacity 3
    wed_slot = ensure_slot(conn, trainer_id, next_wednesday, "08:00", 60, 3)
    ensure_booking(conn, wed_slot, ids["alice"], subs["alice"], "pending_approval")

    # Next Friday open slot gets a pending request from Bob
    friday_slot = ensure_slot(conn, trainer_id, next_friday, "10:00", 60, 2)
    ensure_booking(conn, friday_slot, ids["bob"], subs["bob"], "pending_approval")

    # Next Thursday 09:00 confirmed for Alice
    next_thursday = next_monday + timedelta(days=3)
    thursday_slot = ensure_slot(conn, trainer_id, next_thursday, "09:00", 60, 2)
    ensure_booking(conn, thursday_slot, ids["alice"], subs["alice"], "confirmed")

    # Yesterday canceled slot + booking (past calendar testing)
    yesterday = today - timedelta(days=1)
    canceled_slot = ensure_slot(conn, trainer_id, yesterday, "09:00", 60, 2, status="canceled")
    ensure_booking(conn, canceled_slot, ids["alice"], subs["alice"], "canceled",
                   cancel_reason="Travel", canceled_by=ids["alice"], late_cancel=False)


def seed_favorites(conn, trainer_id, user_ids):
    exercise_names = ["Back Squat", "Bench Press", "Deadlift", "Pull-Up",
                      "Romanian Deadlift", "Dumbbell Curl", "Plank", "Walking Lunge"]
    ex_ids = []
    for name in exercise_names:
        row = conn.execute("SELECT id FROM exercises WHERE name=? COLLATE NOCASE", (name,)).fetchone()
        if row:
            ex_ids.append(row[0])
    for uid in [trainer_id] + list(user_ids):
        for ex_id in ex_ids:
            conn.execute(
                "INSERT OR IGNORE INTO user_exercise_favorites (user_id, exercise_id) VALUES (?, ?)",
                (uid, ex_id),
            )

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--db", default=os.environ.get("GYM_NOTE_DB", str(ROOT / "gym-note.db")))
    args = parser.parse_args()

    db_path = Path(args.db)
    if not db_path.exists():
        raise SystemExit(f"Database not found: {db_path}")

    conn = sqlite3.connect(str(db_path))
    conn.execute("PRAGMA foreign_keys = ON")
    today = date.today()

    try:
        trainer_id, client_id, coaching, client_personal = seed_accounts(conn)
        sub_id = seed_billing(conn, trainer_id, client_id, today)
        seed_notes(conn, trainer_id, client_id, coaching, today)
        g1, _ = seed_goals(conn, coaching, client_id, trainer_id, today)
        photo_dir = Path(os.environ.get("GYM_NOTE_PHOTO_DIR", str(ROOT / "uploads" / "photos")))
        seed_body_data(conn, client_id, trainer_id, today, photo_dir, db_path.parent)

        demo = load_demo()
        template_ids, program_rows = seed_templates_and_programs(conn, demo, coaching, trainer_id, client_id, today)
        upcoming_count, today_sid = seed_training_history(
            conn, coaching, trainer_id, client_id, sub_id, template_ids, program_rows, today
        )
        scheduling_info = seed_scheduling(conn, trainer_id, client_id, sub_id, today)
        form_ids = seed_intake(conn, coaching, trainer_id, client_id, today)
        extra_ids, extra_subs = seed_extra_clients(
            conn, trainer_id, coaching, client_id, sub_id, template_ids, program_rows,
            form_ids, today, photo_dir,
        )
        seed_extra_scheduling(
            conn, trainer_id, client_id, sub_id, extra_ids, extra_subs, scheduling_info, today
        )
        seed_favorites(conn, trainer_id, [client_id] + list(extra_ids.values()))
        seed_notifications(conn, trainer_id, client_id, coaching, today, today_sid, scheduling_info, g1)
        conn.commit()
    except Exception:
        conn.rollback()
        raise
    finally:
        conn.close()

    print(f"Seeded test accounts in {db_path}")
    print(f"  trainer@{'test.local'}: user_id={trainer_id} (admin, coaching workspace={coaching})")
    print(f"  client@test.local: user_id={client_id} (personal workspace={client_personal})")
    print(f"  billing subscription={sub_id}, templates={len(template_ids)} + personal, programs={len(program_rows)}")
    print(f"  new upcoming program assignments={upcoming_count}")
    print(f"  demo clients={len(EXTRA_CLIENTS)} (active/pending/ended), total accounts={len(extra_ids) + 2}")
    print("Login with trainer@test.local / client@test.local using the generated passwords supplied out-of-band.")


if __name__ == "__main__":
    main()
